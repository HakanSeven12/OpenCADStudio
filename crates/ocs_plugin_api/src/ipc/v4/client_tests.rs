//! The plugin's side of a V4 connection against a host that a test plays:
//! every request with its arguments and its answer, and what the plugin gets
//! when the host refuses, answers something else, sends a damaged frame or
//! goes away in the middle of a call.

use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt::Debug;
use std::io::Write;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use document::entities::Point;
use document::xdata::XDataValue;
use interprocess::local_socket::{
    traits::Listener, GenericNamespaced, ListenerOptions, Stream, ToNsName,
};

use crate::dialog::{
    DialogDef, DialogResponse, DialogValue, PanelDef, PanelSnapshot, QuadPanelDef,
    UpdatePanelValues,
};
use crate::host::*;
use crate::ipc::protocol::{
    HostRequest, HostResponse, PluginRequest, PluginResponse, RunnerHandshake,
};
use crate::ipc::transport::{recv, send};
use crate::ipc::v4::client::{RunnerFrame, V4Client, V4PluginHostApi};
use crate::ipc::v4::protocol::{HostToPluginV4, NotificationEnvelope, PluginToHostV4};
use crate::live_map::{MapKind, MapSource, MapTile, MapTileId};
use crate::ops::{OpApply, OpItem, OpItemOutcome, OpItemResult, OpRequest, OpResponse};
use crate::scene::{PanelScene, PanelSurface, SceneRevision, SurfaceReject, SurfaceRejectCode};
use crate::shm::{DocumentSnapshotStore, DocumentViewData};
use crate::tables::{TableReject, TableRejectCode, TableRevision, TableSurface};
use crate::widget::{WidgetReject, WidgetRejectCode, WidgetRevision, WidgetSurface};

/// A plugin connected to a host as its runner connects, and the host's end.
pub(crate) fn connect() -> (V4Client, Stream) {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let name = format!(
        "ocs_plugin_v4_exchange_test_{}_{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    );
    let listener = ListenerOptions::new()
        .name(name.clone().to_ns_name::<GenericNamespaced>().unwrap())
        .create_sync()
        .unwrap();
    let client = V4Client::connect_handshake(&name, "the token").unwrap();
    let mut host = listener.accept().unwrap();
    match recv::<RunnerHandshake>(&mut host).unwrap() {
        RunnerHandshake::TokenV4 {
            token,
            protocol_version,
        } => assert_eq!((token.as_str(), protocol_version), ("the token", 4)),
        other => panic!("a V4 plugin introduces itself as one: {other:?}"),
    }
    (client, host)
}

pub(crate) fn proxy(client: &V4Client) -> V4PluginHostApi {
    client.plugin_host_api(0, Rc::new(RefCell::new(HashMap::new())))
}

fn next_request(host: &mut Stream) -> (u64, Option<u64>, PluginRequest) {
    match recv::<PluginToHostV4>(host).unwrap() {
        PluginToHostV4::Request {
            id,
            tab_id,
            payload,
        } => (id, tab_id, payload),
        other => panic!("expected a request, got {other:?}"),
    }
}

/// A host that gives `answers` to the next requests and then goes away, so a
/// request too many fails. Returns what it was asked, with the tab each
/// request named.
fn host_that_answers(
    mut host: Stream,
    answers: Vec<PluginResponse>,
) -> JoinHandle<Vec<(Option<u64>, String)>> {
    thread::spawn(move || {
        let mut asked = Vec::new();
        for payload in answers {
            let (id, tab_id, request) = next_request(&mut host);
            asked.push((tab_id, format!("{request:?}")));
            send(&mut host, &HostToPluginV4::Response { id, payload }).unwrap();
        }
        asked
    })
}

/// What a plugin gets from a call the host did not carry out.
pub(crate) enum Fails {
    /// An error with the reason.
    Refuses,
    /// This value: the call has no way to say why.
    Gives(String),
}

/// A call into the host, and its result as text.
pub(crate) type HostCall = Box<dyn Fn(&mut dyn HostApi) -> String>;

/// One `HostApi` call, the request it has to put on the wire, a host's
/// answer to it and the value the plugin gets from that answer.
pub(crate) struct Exchange {
    pub(crate) call: HostCall,
    request: PluginRequest,
    answer: PluginResponse,
    gives: String,
    pub(crate) fails: Fails,
}

fn refuses<T: Debug>(
    call: impl Fn(&mut dyn HostApi) -> Result<T, String> + 'static,
    request: PluginRequest,
    answer: PluginResponse,
    gives: T,
) -> Exchange {
    Exchange {
        call: Box::new(move |host| format!("{:?}", call(host))),
        request,
        answer,
        gives: format!("{:?}", Ok::<T, String>(gives)),
        fails: Fails::Refuses,
    }
}

fn falls_back<T: Debug>(
    call: impl Fn(&mut dyn HostApi) -> T + 'static,
    request: PluginRequest,
    answer: PluginResponse,
    gives: T,
    fallback: T,
) -> Exchange {
    Exchange {
        call: Box::new(move |host| format!("{:?}", call(host))),
        request,
        answer,
        gives: format!("{gives:?}"),
        fails: Fails::Gives(format!("{fallback:?}")),
    }
}

fn h(value: u64) -> Handle {
    Handle::new(value)
}

fn point(handle: u64, x: f64) -> EntityType {
    let mut point = Point::from_coords(x, 2.0, 3.0);
    point.common.handle = h(handle);
    EntityType::Point(point)
}

fn record() -> ExtendedDataRecord {
    let mut record = ExtendedDataRecord::new("PIPES");
    record.add_value(XDataValue::String("DN200".into()));
    record
}

fn entries() -> Vec<XRecordEntry> {
    vec![XRecordEntry::int32(90, 7), XRecordEntry::string(1, "DN200")]
}

fn path() -> Vec<String> {
    vec!["PIPES".into(), "NETWORK".into()]
}

const PATH: &[&str] = &["PIPES", "NETWORK"];

fn chain() -> ParametricChain {
    ParametricChain {
        plane: ParametricPlane::Plan,
        segments: vec![ParametricSegment {
            def: CurveSegmentDef {
                length: 25.0,
                ramp: Ramp::Polynomial {
                    degree: 1,
                    coeffs: [0.0, 0.01, 0.0, 0.0],
                },
                cross_slope: None,
            },
            start_point: [10.0, 20.0],
            start_direction: 0.5,
        }],
        layer: "AXIS".into(),
    }
}

fn class() -> PluginClassDeclaration {
    PluginClassDeclaration {
        class_id: "pipes.pipe".into(),
        schema_version: 2,
        grip_schema: vec![PluginGripSchemaEntry {
            grip_id: 1,
            param_name: "length".into(),
            drives: Some(PluginGripAnchor {
                segment: 0,
                at_start: false,
                anchor: AnchorLaw::Length,
            }),
        }],
        parameters: Vec::new(),
    }
}

fn instance() -> PluginClassInstance {
    PluginClassInstance {
        class_id: "pipes.pipe".into(),
        schema_version: 2,
        design: PluginDisplayDescriptor::ParametricChain(chain()),
        tolerance: 0.01,
        layer: "PIPE".into(),
        design_record: "{}".into(),
        selectable_custom: true,
    }
}

fn grip() -> PluginGrip {
    PluginGrip {
        grip_id: 4,
        anchor: Some(h(0x20)),
        point: [1.0, 2.0, 0.0],
        axis: None,
        xy_plane: true,
        shape: PluginGripShape::Triangle,
    }
}

fn values() -> HashMap<String, DialogValue> {
    HashMap::from([("diameter".to_string(), DialogValue::Number(200.0))])
}

fn layer() -> LayerConfig {
    LayerConfig {
        name: "PIPE".into(),
        locked: Some(true),
        ..Default::default()
    }
}

fn geo_location() -> GeoLocation {
    GeoLocation {
        coordinate_system: "EPSG:5254".into(),
        design_point: [0.0, 0.0, 0.0],
        reference_point: [500_000.0, 4_400_000.0, 0.0],
        north_direction: [0.0, 1.0],
    }
}

fn picks() -> PluginConstraint {
    let pick = |handle, x| PluginConstraintPick {
        handle: Some(h(handle)),
        point: [x, 0.0, 0.0],
        whole_curve: false,
    };
    PluginConstraint::Coincident {
        first: pick(0x20, 1.0),
        second: pick(0x21, 2.0),
    }
}

fn map_source() -> MapSource {
    MapSource {
        id: "roads".into(),
        kind: MapKind::Road,
        name: "Roads".into(),
        credit: "the mappers".into(),
        north_west: [-1000.0, 1000.0],
        side: 2000.0,
        tile_pixels: 256,
        deepest: 18,
        opacity: 1.0,
        metre: 1.0,
    }
}

/// The calls that every host carries out itself.
fn calls_of_every_host() -> Vec<Exchange> {
    use PluginRequest as Ask;
    use PluginResponse as Say;
    let told = |call: fn(&mut dyn HostApi), request| falls_back(call, request, Say::Ok, (), ());
    vec![
        told(|host| host.push_info("a"), Ask::PushInfo("a".into())),
        told(|host| host.push_output("b"), Ask::PushOutput("b".into())),
        told(|host| host.push_error("c"), Ask::PushError("c".into())),
        told(|host| host.bump_geometry(), Ask::BumpGeometry),
        told(|host| host.set_dirty(), Ask::SetDirty),
        told(|host| host.push_undo("Pipe"), Ask::PushUndo { label: "Pipe".into() }),
        told(
            |host| host.begin_undo_group("Pipes"),
            Ask::BeginUndoGroup { label: "Pipes".into() },
        ),
        told(|host| host.end_undo_group(), Ask::EndUndoGroup),
        told(
            |host| host.begin_undo_group_joining("Pipes", 3, 14),
            Ask::BeginUndoGroupJoining { label: "Pipes".into(), tab_id: 3, version: 14 },
        ),
        falls_back(
            |host| host.add_entity(point(0, 1.0)),
            Ask::AddEntity(point(0, 1.0)),
            Say::Handle(h(0x30)),
            h(0x30),
            Handle::NULL,
        ),
        falls_back(
            |host| host.add_entities(vec![point(0, 1.0), point(0, 2.0)]),
            Ask::AddEntities(vec![point(0, 1.0), point(0, 2.0)]),
            Say::Handles(vec![h(0x30), Handle::NULL]),
            vec![h(0x30), Handle::NULL],
            Vec::new(),
        ),
        falls_back(
            |host| host.update_entity(point(0x30, 5.0)),
            Ask::UpdateEntity(point(0x30, 5.0)),
            Say::Bool(true),
            true,
            false,
        ),
        falls_back(
            |host| host.update_entities(vec![point(0x30, 5.0), point(0x31, 6.0)]),
            Ask::UpdateEntities(vec![point(0x30, 5.0), point(0x31, 6.0)]),
            Say::Bools(vec![true, false]),
            vec![true, false],
            vec![false, false],
        ),
        falls_back(
            |host| host.remove_entity(h(0x30)),
            Ask::RemoveEntity { handle: h(0x30) },
            Say::Bool(true),
            true,
            false,
        ),
        falls_back(
            |host| host.remove_entities(vec![h(0x30), h(0x31)]),
            Ask::RemoveEntities { handles: vec![h(0x30), h(0x31)] },
            Say::Bools(vec![false, true]),
            vec![false, true],
            vec![false, false],
        ),
        falls_back(
            |host| host.read_record(h(0x30), "PIPES").cloned(),
            Ask::ReadRecord { handle: h(0x30), app_name: "PIPES".into() },
            Say::Record(Some(record())),
            Some(record()),
            None,
        ),
        falls_back(
            |host| host.write_record(h(0x30), record()),
            Ask::WriteRecord { handle: h(0x30), record: record() },
            Say::Bool(true),
            true,
            false,
        ),
        falls_back(
            |host| host.remove_record(h(0x30), "PIPES"),
            Ask::RemoveRecord { handle: h(0x30), app_name: "PIPES".into() },
            Say::Bool(true),
            true,
            false,
        ),
    ]
}

/// The calls that came with later API versions: a host may not know them.
pub(crate) fn calls_of_later_versions() -> Vec<Exchange> {
    let mut calls = later_calls_that_say_why();
    calls.extend(later_calls_that_do_not());
    calls
}

fn later_calls_that_say_why() -> Vec<Exchange> {
    let mut calls = drawing_calls();
    calls.extend(record_calls());
    calls.extend(display_calls());
    calls
}

fn drawing_calls() -> Vec<Exchange> {
    use PluginRequest as Ask;
    use PluginResponse as Say;
    vec![
        refuses(
            |host| host.query_entities("{\"type\":\"LINE\"}"),
            Ask::QueryEntities { query: "{\"type\":\"LINE\"}".into() },
            Say::EntityPage(Ok(EntityPage {
                entities: vec![point(0x30, 1.0)],
                count: 12,
                next_offset: Some(1),
            })),
            EntityPage { entities: vec![point(0x30, 1.0)], count: 12, next_offset: Some(1) },
        ),
        refuses(
            |host| host.set_system_variable("LTSCALE", HostSettingValue::Number(2.0)),
            Ask::SetSystemVariable {
                name: "LTSCALE".into(),
                value: HostSettingValue::Number(2.0),
            },
            Say::SystemVariableResult(Ok(HostSettingValue::Number(2.0))),
            HostSettingValue::Number(2.0),
        ),
        refuses(
            |host| host.update_entities_transaction("Move", vec![point(0x30, 9.0)]),
            Ask::UpdateEntitiesTransaction {
                label: "Move".into(),
                entities: vec![point(0x30, 9.0)],
            },
            Say::EntityTransactionResult(Ok(())),
            (),
        ),
        refuses(
            |host| host.set_selection(&[h(0x30), h(0x31)]),
            Ask::SetSelection { handles: vec![h(0x30), h(0x31)] },
            Say::SelectionResult(Ok(())),
            (),
        ),
        refuses(
            |host| {
                host.solid_operation(SolidOperation::Boolean {
                    first: h(1),
                    second: h(2),
                    operation: SolidBoolean::Subtract,
                    layer: None,
                    keep_operands: true,
                })
            },
            Ask::SolidOperation {
                operation: SolidOperation::Boolean {
                    first: h(1),
                    second: h(2),
                    operation: SolidBoolean::Subtract,
                    layer: None,
                    keep_operands: true,
                },
            },
            Say::SolidResult(Ok(h(3))),
            h(3),
        ),
        refuses(
            |host| host.run_command(CommandRequest::Run { line: "OFFSET 5".into() }),
            Ask::RunCommand { request: CommandRequest::Run { line: "OFFSET 5".into() } },
            Say::CommandResult(Ok(CommandOutcome { added: 1, ..Default::default() })),
            CommandOutcome { added: 1, ..Default::default() },
        ),
        refuses(
            |host| host.table_operation(TableOperation::LayerSetCurrent { name: "PIPE".into() }),
            Ask::TableOperation {
                operation: TableOperation::LayerSetCurrent { name: "PIPE".into() },
            },
            Say::TableResult(Ok(h(0x10))),
            h(0x10),
        ),
        refuses(
            |host| host.set_reference_only(h(0x30), true),
            Ask::SetReferenceOnly { handle: h(0x30), reference_only: true },
            Say::SetReferenceOnlyResult(Ok(())),
            (),
        ),
        refuses(
            |host| host.entities_batch(&[h(0x30), h(0x31)]),
            Ask::GetEntitiesBatch { handles: vec![h(0x30), h(0x31)] },
            Say::GetEntitiesBatchResult(Ok(vec![Some(point(0x30, 1.0)), None])),
            vec![Some(point(0x30, 1.0)), None],
        ),
        refuses(
            |host| host.constraint_create(picks()),
            Ask::CreateConstraint { constraint: picks() },
            Say::CreateConstraintResult(Ok(())),
            (),
        ),
        refuses(
            |host| host.set_geo_location(&geo_location()),
            Ask::SetGeoLocation { location: geo_location() },
            Say::GeoLocationSet(Ok(h(0x77))),
            h(0x77),
        ),
        refuses(
            |host| host.remove_geo_location(),
            Ask::RemoveGeoLocation,
            Say::GeoLocationRemoved(Ok(true)),
            true,
        ),
        refuses(
            |host| host.entity_bounds(&point(0x30, 1.0)),
            Ask::EntityBounds { entity: Box::new(point(0x30, 1.0)) },
            Say::EntityBounds(Ok(Some(([1.0, 2.0, 3.0], [1.0, 2.0, 3.0])))),
            Some(([1.0, 2.0, 3.0], [1.0, 2.0, 3.0])),
        ),
        refuses(
            |host| host.xrefs(),
            Ask::Xrefs,
            Say::Xrefs(Ok(Vec::new())),
            Vec::new(),
        ),
        refuses(
            |host| host.plot_media_names("PDF"),
            Ask::PlotMediaNames { device: "PDF".into() },
            Say::PlotMediaNames(Ok(vec!["ISO A3".into()])),
            vec!["ISO A3".to_string()],
        ),
        refuses(
            |host| host.set_draw_order(&[h(0x30)], DrawOrderPlacement::Above(vec![h(0x31)])),
            Ask::SetDrawOrder {
                handles: vec![h(0x30)],
                placement: DrawOrderPlacement::Above(vec![h(0x31)]),
            },
            Say::SetDrawOrderResult(Ok(())),
            (),
        ),
    ]
}

fn record_calls() -> Vec<Exchange> {
    use PluginRequest as Ask;
    use PluginResponse as Say;
    vec![
        refuses(
            |host| host.create_xrecord(PATH, "P1", entries()),
            Ask::CreateXRecord { dictionary_path: path(), name: "P1".into(), entries: entries() },
            Say::XRecordCreateResult(Ok(h(0x40))),
            h(0x40),
        ),
        refuses(
            |host| host.read_xrecord(PATH, "P1"),
            Ask::ReadXRecord { dictionary_path: path(), name: "P1".into() },
            Say::XRecordEntries(Ok(entries())),
            entries(),
        ),
        refuses(
            |host| host.update_xrecord(PATH, "P1", entries()),
            Ask::UpdateXRecord { dictionary_path: path(), name: "P1".into(), entries: entries() },
            Say::XRecordUpdateResult(Ok(h(0x40))),
            h(0x40),
        ),
        refuses(
            |host| host.delete_xrecord(PATH, "P1"),
            Ask::DeleteXRecord { dictionary_path: path(), name: "P1".into() },
            Say::XRecordDeleteResult(Ok(XRecord::new())),
            XRecord::new(),
        ),
        refuses(
            |host| host.list_xrecords(PATH),
            Ask::ListXRecords { dictionary_path: path() },
            Say::XRecordNames(Ok(vec!["P1".into(), "P2".into()])),
            vec!["P1".to_string(), "P2".to_string()],
        ),
        refuses(
            |host| {
                host.read_xrecords(&[XRecordRead { dictionary_path: path(), name: "P1".into() }])
            },
            Ask::ReadXRecords {
                reads: vec![XRecordRead { dictionary_path: path(), name: "P1".into() }],
            },
            Say::ReadXRecordsResult(Ok(vec![Ok(entries()), Err("no P2".into())])),
            vec![Ok(entries()), Err("no P2".to_string())],
        ),
        refuses(
            |host| {
                host.update_xrecords(&[XRecordUpdate {
                    dictionary_path: path(),
                    name: "P1".into(),
                    entries: entries(),
                }])
            },
            Ask::UpdateXRecords {
                updates: vec![XRecordUpdate {
                    dictionary_path: path(),
                    name: "P1".into(),
                    entries: entries(),
                }],
            },
            Say::UpdateXRecordsResult(Ok(vec![Ok(h(0x40))])),
            vec![Ok(h(0x40))],
        ),
        refuses(
            |host| host.list_xrecords_with_entries(PATH),
            Ask::ListXRecordsWithEntries { dictionary_path: path() },
            Say::ListXRecordsWithEntriesResult(Ok(vec![("P1".into(), entries())])),
            vec![("P1".to_string(), entries())],
        ),
    ]
}

fn display_calls() -> Vec<Exchange> {
    use PluginRequest as Ask;
    use PluginResponse as Say;
    let grip_info = GripInfo {
        grip_id: 0,
        point: [1.0, 2.0, 3.0],
        moves_entity: true,
        shape: "square".into(),
        axis: None,
    };
    let sample = ParametricSample { point: [12.0, 21.0], direction: [0.8, 0.6] };
    let row = PluginClassParameterRow {
        name: "length".into(),
        value_kind: PluginClassParameterKind::Real,
        editable: true,
        value: Some("25".into()),
    };
    let snapshot = PanelSnapshot {
        panel_id: "pipes".into(),
        plugin_id: "test.pipes".into(),
        tab_id: 3,
        values: values(),
        raw_text: HashMap::new(),
        errors: vec!["too thin".into()],
    };
    let anchored = PluginGripDecl {
        grip: grip(),
        reference: Some(PluginGripRef {
            kind: "pipes.pipe".into(),
            handle: h(0x20),
            path: "end".into(),
            slot: Some(1),
        }),
    };
    let based = PluginGripBased { grip: grip(), drafting_base: Some([0.0, 0.0, 0.0]) };
    let (anchored_call, based_call) = (anchored.clone(), based.clone());
    vec![
        refuses(
            |host| host.entity_grips(h(0x30)),
            Ask::EntityGrips { handle: h(0x30) },
            Say::EntityGripsResult(Ok(vec![grip_info.clone()])),
            vec![grip_info],
        ),
        refuses(
            |host| host.grip_drag(h(0x30), 2, [4.0, 5.0, 6.0]),
            Ask::GripDrag { handle: h(0x30), grip_id: 2, to: [4.0, 5.0, 6.0] },
            Say::GripDragResult(Ok(())),
            (),
        ),
        refuses(
            |host| host.set_plugin_grips("not sent", vec![grip()]),
            Ask::SetPluginGrips { grips: vec![grip()] },
            Say::SetPluginGripsResult(Ok(())),
            (),
        ),
        refuses(
            move |host| host.set_plugin_grips_ref("not sent", vec![anchored_call.clone()]),
            Ask::SetPluginGripsRef { grips: vec![anchored] },
            Say::SetPluginGripsResult(Ok(())),
            (),
        ),
        refuses(
            move |host| host.set_plugin_grips_based("not sent", vec![based_call.clone()]),
            Ask::SetPluginGripsBased { grips: vec![based] },
            Say::SetPluginGripsResult(Ok(())),
            (),
        ),
        refuses(
            |host| host.stage_parametric_chain("axis", &chain(), 0.01),
            Ask::StageParametricChain {
                reference_name: "axis".into(),
                chain: chain(),
                tolerance: 0.01,
            },
            Say::StageParametricChainResult(Ok(vec![h(0x50)])),
            vec![h(0x50)],
        ),
        refuses(
            |host| host.sample_parametric(&chain(), 12.5),
            Ask::SampleParametric { chain: chain(), s: 12.5 },
            Say::SampleParametricResult(Ok(Some(sample))),
            Some(sample),
        ),
        refuses(
            |host| host.validate_parametric_chain(&chain(), 0.01),
            Ask::ValidateParametricChain { chain: chain(), tolerance: 0.01 },
            Say::ValidateParametricChainResult(Ok(())),
            (),
        ),
        refuses(
            |host| host.register_plugin_class("not sent", &class()),
            Ask::RegisterPluginClass { class: class() },
            Say::RegisterPluginClassResult(Ok(())),
            (),
        ),
        refuses(
            |host| host.stage_plugin_class_instance("not sent", &instance()),
            Ask::StagePluginClassInstance { instance: instance() },
            Say::StagePluginClassInstanceResult(Ok(vec![h(0x51), h(0x52)])),
            vec![h(0x51), h(0x52)],
        ),
        refuses(
            |host| host.plugin_class_instance_properties(h(0x51)),
            Ask::PluginClassInstanceProperties { handle: h(0x51) },
            Say::PluginClassInstancePropertiesResult(Ok(vec![row.clone()])),
            vec![row],
        ),
        refuses(
            |host| host.panel_snapshot("pipes"),
            Ask::PanelSnapshot { panel_id: "pipes".into() },
            Say::PanelSnapshot(Ok(snapshot.clone())),
            snapshot,
        ),
    ]
}

fn later_calls_that_do_not() -> Vec<Exchange> {
    let mut calls = panel_calls();
    calls.extend(property_calls());
    calls
}

fn property_calls() -> Vec<Exchange> {
    use PluginRequest as Ask;
    use PluginResponse as Say;
    let sections = || {
        vec![PropertySection {
            title: "Pipe".into(),
            rows: vec![PropertyRow { label: "Material".into(), value: "PVC".into() }],
        }]
    };
    let layout = || crate::host::SelectionPropertiesLayout {
        placement: crate::host::SectionPlacement::Top,
        covered_attributes: vec![(Handle::new(0x30), vec!["NUMBER".into()])],
    };
    let editable = || {
        vec![EditablePropertySection {
            id: "pipe".into(),
            title: "Pipe".into(),
            targets: vec![h(0x30)],
            rows: vec![EditablePropertyRow {
                id: "dn".into(),
                label: "Diameter".into(),
                value: PropertyValue::Number(200.0),
                display: "200 mm".into(),
                editor: PropertyEditor::Number { min: Some(50.0), max: None },
            }],
        }]
    };
    let tile = || MapTile { id: MapTileId { zoom: 3, x: 4, y: 5 }, picture: vec![1, 2, 3] };
    vec![
        falls_back(
            |host| host.system_variable("LTSCALE"),
            Ask::GetSystemVariable { name: "LTSCALE".into() },
            Say::SystemVariable(Some(HostSettingValue::Number(2.0))),
            Some(HostSettingValue::Number(2.0)),
            None,
        ),
        falls_back(
            |host| host.document_path(3),
            Ask::DocumentPath { tab_id: 3 },
            Say::DocumentPath(Some("/drawings/pipes.dwg".into())),
            Some(std::path::PathBuf::from("/drawings/pipes.dwg")),
            None,
        ),
        falls_back(
            |host| host.selection(),
            Ask::GetSelection,
            Say::Selection(vec![h(0x30)]),
            vec![h(0x30)],
            Vec::new(),
        ),
        falls_back(
            |host| host.add_layer(layer()),
            Ask::AddLayer(layer()),
            Say::OptHandle(Some(h(0x12))),
            Some(h(0x12)),
            None,
        ),
        falls_back(
            |host| host.modify_layer(layer()),
            Ask::ModifyLayer(layer()),
            Say::Bool(true),
            true,
            false,
        ),
        falls_back(
            |host| host.execute_command("REGEN"),
            Ask::ExecuteCommand("REGEN".into()),
            Say::Bool(true),
            true,
            false,
        ),
        falls_back(
            |host| host.register_command_name("PIPE"),
            Ask::RegisterCommandName("PIPE".into()),
            Say::Ok,
            (),
            (),
        ),
        falls_back(
            |host| host.unregister_command_name("PIPE"),
            Ask::UnregisterCommandName("PIPE".into()),
            Say::Ok,
            (),
            (),
        ),
        falls_back(
            |host| host.set_ribbon_enabled("PIPE", false),
            Ask::SetRibbonEnabled { tool_id: "PIPE".into(), enabled: false },
            Say::RibbonEnabledSet(true),
            true,
            false,
        ),
        falls_back(
            |host| host.set_status_text("flow", Some("12 l/s")),
            Ask::SetStatusText { slot: "flow".into(), text: Some("12 l/s".into()) },
            Say::StatusTextSet(true),
            true,
            false,
        ),
        falls_back(
            move |host| host.set_selection_properties(3, 7, sections()),
            Ask::SetSelectionProperties { tab_id: 3, revision: 7, sections: sections() },
            Say::Bool(true),
            true,
            false,
        ),
        falls_back(
            move |host| host.set_editable_selection_properties(3, 7, editable()),
            Ask::SetEditableSelectionProperties { tab_id: 3, revision: 7, sections: editable() },
            Say::Bool(true),
            true,
            false,
        ),
        falls_back(
            move |host| host.set_selection_properties_layout(3, 7, layout()),
            Ask::SetSelectionPropertiesLayout { tab_id: 3, revision: 7, layout: layout() },
            Say::Bool(true),
            true,
            false,
        ),
        falls_back(
            |host| host.set_map_sources(3, vec![map_source()]),
            Ask::SetMapSources { tab_id: 3, sources: vec![map_source()] },
            Say::Bool(true),
            true,
            false,
        ),
        falls_back(
            move |host| host.add_map_tiles("roads", vec![tile()], Some("offline".into())),
            Ask::AddMapTiles {
                source: "roads".into(),
                tiles: vec![tile()],
                trouble: Some("offline".into()),
            },
            Say::Bool(true),
            true,
            false,
        ),
    ]
}

fn panel_calls() -> Vec<Exchange> {
    use PluginRequest as Ask;
    use PluginResponse as Say;
    let quads = || vec![QuadPanelDef::new("a", "Pipe"), QuadPanelDef::new("b", "Valve")];
    let extended = || UpdatePanelValues::from_values(values());
    let scene = || PanelScene { revision: SceneRevision(4), elements: Vec::new() };
    let publish = |surface| Ask::PanelSurfacePublish { panel_id: "pipes".into(), surface };
    vec![
        falls_back(
            |host| host.show_dialog(DialogDef::new("Pipe")),
            Ask::ShowDialog(DialogDef::new("Pipe")),
            Say::DialogResult(DialogResponse::Submitted(values())),
            DialogResponse::Submitted(values()),
            DialogResponse::Cancelled,
        ),
        falls_back(
            |host| host.register_panel(PanelDef::new("pipes", "Pipes")),
            Ask::RegisterPanel(PanelDef::new("pipes", "Pipes")),
            Say::PanelRegistered(true),
            true,
            false,
        ),
        falls_back(
            |host| host.update_panel("pipes", values()),
            Ask::UpdatePanel { panel_id: "pipes".into(), values: values() },
            Say::PanelUpdated(true),
            true,
            false,
        ),
        falls_back(
            move |host| host.update_panel_values_extended("pipes", extended()),
            Ask::UpdatePanelValues { panel_id: "pipes".into(), values: extended() },
            Say::PanelUpdated(true),
            true,
            false,
        ),
        falls_back(
            |host| host.refresh_table("pipes"),
            Ask::RefreshPanelTable { panel_id: "pipes".into() },
            Say::Bool(true),
            true,
            false,
        ),
        falls_back(
            |host| host.toggle_panel("pipes", Some(true)),
            Ask::TogglePanel { panel_id: "pipes".into(), show: Some(true) },
            Say::PanelToggled(true),
            true,
            false,
        ),
        falls_back(
            move |host| host.register_quad_panels("not sent", &quads()),
            Ask::RegisterQuadPanels { panels: quads() },
            Say::QuadPanelsRegistered {
                ok: vec![true, false],
                errors: vec![String::new(), "the id is taken".into()],
            },
            vec![true, false],
            vec![false, false],
        ),
        falls_back(
            |host| host.unregister_quad_panels("not sent", &["a", "b"]),
            Ask::UnregisterQuadPanels { panel_ids: vec!["a".into(), "b".into()] },
            Say::QuadPanelsRegistered {
                ok: vec![true, false],
                errors: vec![String::new(), "not yours".into()],
            },
            vec![true, false],
            vec![false, false],
        ),
        falls_back(
            move |host| host.panel_surface_publish("pipes", scene()),
            publish(PanelSurface::Scene(scene())),
            Say::PanelSurfacePublished(Ok(SceneRevision(4))),
            Ok(SceneRevision(4)),
            Err(SurfaceReject { code: SurfaceRejectCode::Unattached, current_revision: None }),
        ),
        falls_back(
            |host| host.panel_widget_publish("pipes", WidgetSurface::new(WidgetRevision(5))),
            publish(PanelSurface::Widgets(WidgetSurface::new(WidgetRevision(5)))),
            Say::PanelWidgetPublished(Ok(WidgetRevision(5))),
            Ok(WidgetRevision(5)),
            Err(WidgetReject { code: WidgetRejectCode::Unattached, current_revision: None }),
        ),
        falls_back(
            |host| host.panel_table_publish("pipes", TableSurface::new(TableRevision(6), vec![])),
            publish(PanelSurface::Tables(TableSurface::new(TableRevision(6), vec![]))),
            Say::PanelTablePublished(Ok(TableRevision(6))),
            Ok(TableRevision(6)),
            Err(TableReject { code: TableRejectCode::Unattached, current_revision: None }),
        ),
    ]
}

fn all_calls() -> Vec<Exchange> {
    let mut calls = calls_of_every_host();
    calls.extend(calls_of_later_versions());
    calls
}

/// Every call puts its arguments into the one request meant for it, and gives
/// the plugin what the host answered.
#[test]
fn each_call_asks_the_host_and_gives_its_answer() {
    let (client, host) = connect();
    let mut api = proxy(&client);
    let (mut calls, mut answers) = (Vec::new(), Vec::new());
    for Exchange { call, request, answer, gives, .. } in all_calls() {
        calls.push((call, format!("{request:?}"), gives));
        answers.push(answer);
    }
    let host = host_that_answers(host, answers);
    for (call, request, gives) in &calls {
        assert_eq!(&call(&mut api), gives, "{request}");
    }
    let asked = host.join().unwrap();
    assert_eq!(asked.len(), calls.len());
    for ((_, asked), (_, request, _)) in asked.iter().zip(&calls) {
        assert_eq!(asked, request);
    }
}

/// A host that cannot serve a request answers an error, and one of another
/// version may answer a frame the plugin does not expect. The plugin gets a
/// reason where the call has one to give, and else the value that stands for
/// "not done"; the connection goes on.
#[test]
fn a_request_the_host_does_not_carry_out_fails_and_the_next_one_works() {
    /// What the host answers.
    type Answer = fn() -> PluginResponse;
    let failures: [(Answer, &str); 2] = [
        (|| PluginResponse::Error("the drawing is busy".into()), "the drawing is busy"),
        (|| PluginResponse::TabId(9), "unexpected"),
    ];
    for (answer, reason) in failures {
        let (client, host) = connect();
        let mut api = proxy(&client);
        let calls = all_calls();
        let mut answers: Vec<_> = calls.iter().map(|_| answer()).collect();
        answers.push(PluginResponse::Bool(true));
        let host = host_that_answers(host, answers);
        for Exchange { call, request, fails, .. } in &calls {
            let got = call(&mut api);
            match fails {
                Fails::Refuses => {
                    assert!(got.starts_with("Err(") && got.contains(reason), "{request:?}: {got}")
                }
                Fails::Gives(fallback) => assert_eq!(&got, fallback, "{request:?}"),
            }
        }
        assert!(api.execute_command("REGEN"));
        host.join().unwrap();
    }
}

/// The host goes away while a call waits for its answer. That call and every
/// later one end, as failed.
#[test]
fn a_host_that_goes_away_ends_the_call_that_waits_and_all_later_ones() {
    let (client, mut host) = connect();
    let mut api = proxy(&client);
    let host = thread::spawn(move || next_request(&mut host).2);
    let waited = api.run_command(CommandRequest::Run { line: "OFFSET 5".into() });
    assert!(waited.is_err(), "{waited:?}");
    assert!(matches!(host.join().unwrap(), PluginRequest::RunCommand { .. }));

    for Exchange { call, request, fails, .. } in all_calls() {
        let got = call(&mut api);
        match fails {
            Fails::Refuses => assert!(got.starts_with("Err("), "{request:?}: {got}"),
            Fails::Gives(fallback) => assert_eq!(got, fallback, "{request:?}"),
        }
    }
    assert_eq!(api.document().entities().count(), 0);
    assert_eq!(api.document_reader().entity_count(), 0);
    assert!(client.recv_runner_frame().is_err());
    assert!(matches!(
        client.recv_runner_frame_timeout(Duration::from_secs(600)),
        Err(mpsc::RecvTimeoutError::Disconnected)
    ));
    let sender = api.plugin_request_sender().unwrap();
    assert!(sender.request(PluginRequest::GetSelection).is_err());
    assert!(sender.post(PluginRequest::SetDirty).is_err());
}

/// A frame that is not one ends the connection: the call that waits fails
/// instead of waiting for good, though the host still holds its end.
#[test]
fn a_damaged_frame_fails_the_call_that_waits() {
    let frame = |bytes: &[u8]| [&(bytes.len() as u64).to_le_bytes()[..], bytes].concat();
    let damaged = [
        ("no such frame kind", frame(&[0xff; 12])),
        ("ends inside the answer", frame(&[1, 0, 0, 0, 1, 0])),
        ("an empty frame", 0u64.to_le_bytes().to_vec()),
        ("larger than any frame", u64::MAX.to_le_bytes().to_vec()),
    ];
    for (what, bytes) in damaged {
        let (client, mut host) = connect();
        let api = proxy(&client);
        let host = thread::spawn(move || {
            next_request(&mut host);
            host.write_all(&bytes).unwrap();
            host
        });
        let got = api.read_xrecord(PATH, "P1");
        assert!(got.is_err(), "{what}: {got:?}");
        assert!(client.recv_runner_frame().is_err(), "{what}");
        drop(host.join().unwrap());
    }
}

/// An answer nobody waits for (a call that gave up) is skipped.
#[test]
fn an_answer_to_no_request_is_skipped() {
    let (client, mut host) = connect();
    let api = proxy(&client);
    let host = thread::spawn(move || {
        let (id, ..) = next_request(&mut host);
        for (id, handle) in [(id + 100, 1), (id, 2)] {
            let payload = PluginResponse::Selection(vec![h(handle)]);
            send(&mut host, &HostToPluginV4::Response { id, payload }).unwrap();
        }
    });
    assert_eq!(api.selection(), [h(2)]);
    host.join().unwrap();
}

/// A request names the drawing the plugin works on: none until the plugin
/// asked which it is, that one then, and the opened one after `DrawingOpen`.
#[test]
fn requests_name_the_drawing_the_session_works_on() {
    let open = || TableOperation::DrawingOpen { path: "/b.dwg".into(), layout: None };
    let (client, host) = connect();
    let mut api = proxy(&client);
    let host = host_that_answers(
        host,
        vec![
            PluginResponse::Ok,
            PluginResponse::TabId(3),
            PluginResponse::Ok,
            PluginResponse::TableResult(Err("no such file".into())),
            PluginResponse::TableResult(Ok(Handle::NULL)),
            PluginResponse::TabId(8),
            PluginResponse::Ok,
        ],
    );
    api.set_dirty();
    assert_eq!(api.tab_id(), 3);
    assert_eq!(api.tab_id(), 3);
    api.set_dirty();
    assert!(api.table_operation(open()).is_err());
    assert_eq!(api.tab_id(), 3);
    assert!(api.table_operation(open()).is_ok());
    assert_eq!(api.tab_id(), 8);
    api.set_dirty();
    let named: Vec<_> = host.join().unwrap().into_iter().map(|(tab, _)| tab).collect();
    assert_eq!(named, [None, None, Some(3), Some(3), Some(3), None, Some(8)]);
}

/// A plugin's own thread works on the drawing its command ran in, and on the
/// one it opens itself.
#[test]
fn a_plugin_thread_follows_the_drawing_it_opens() {
    let (client, host) = connect();
    let api = client.plugin_host_api_for_tab(Some(5), Rc::new(RefCell::new(HashMap::new())));
    let sender = api.plugin_request_sender().unwrap();
    let host = host_that_answers(
        host,
        vec![
            PluginResponse::Ok,
            PluginResponse::TabId(5),
            PluginResponse::TableResult(Ok(Handle::NULL)),
            PluginResponse::TabId(9),
            PluginResponse::Ok,
        ],
    );
    let plugin = thread::spawn(move || {
        let ask = |request| sender.request(request).unwrap();
        ask(PluginRequest::SetDirty);
        ask(PluginRequest::GetTabId);
        ask(PluginRequest::TableOperation {
            operation: TableOperation::DrawingOpen { path: "/b.dwg".into(), layout: None },
        });
        ask(PluginRequest::SetDirty);
    });
    plugin.join().unwrap();
    let named: Vec<_> = host.join().unwrap().into_iter().map(|(tab, _)| tab).collect();
    assert_eq!(named, [Some(5), None, Some(5), None, Some(9)]);
}

/// Posts go out without their answers until 128 wait; the next one waits
/// itself, so a plugin cannot run far ahead of its host.
#[test]
fn a_post_waits_once_128_are_unanswered() {
    let (client, mut host) = connect();
    let sender = proxy_for_posts(&client);
    let answered = Arc::new(AtomicBool::new(false));
    let host_answered = Arc::clone(&answered);
    let host = thread::spawn(move || {
        for _ in 0..128 {
            next_request(&mut host);
        }
        let (id, _, last) = next_request(&mut host);
        host_answered.store(true, Ordering::SeqCst);
        let payload = PluginResponse::Ok;
        send(&mut host, &HostToPluginV4::Response { id, payload }).unwrap();
        last
    });
    for n in 0..128 {
        sender.post(PluginRequest::PushOutput(n.to_string())).unwrap();
        assert!(!answered.load(Ordering::SeqCst));
    }
    sender.post(PluginRequest::PushOutput("last".into())).unwrap();
    assert!(answered.load(Ordering::SeqCst), "the 129th waits for the host");
    assert!(matches!(host.join().unwrap(), PluginRequest::PushOutput(line) if line == "last"));
}

fn proxy_for_posts(client: &V4Client) -> Box<dyn PluginRequestSender> {
    client
        .plugin_host_api_for_tab(Some(1), Rc::new(RefCell::new(HashMap::new())))
        .plugin_request_sender()
        .unwrap()
}

/// A record is asked for once and kept, until the plugin changes it.
#[test]
fn a_record_is_read_again_after_the_plugin_changed_it() {
    let (client, host) = connect();
    let mut api = proxy(&client);
    let host = host_that_answers(
        host,
        vec![
            PluginResponse::Record(Some(ExtendedDataRecord::new("PIPES"))),
            PluginResponse::Bool(true),
            PluginResponse::Record(Some(record())),
            PluginResponse::Bool(true),
            PluginResponse::Record(None),
        ],
    );
    let read = |api: &V4PluginHostApi| api.read_record(h(0x30), "PIPES").cloned();
    assert_eq!(read(&api), Some(ExtendedDataRecord::new("PIPES")));
    assert_eq!(read(&api), Some(ExtendedDataRecord::new("PIPES")));
    assert!(api.write_record(h(0x30), record()));
    assert_eq!(read(&api), Some(record()));
    assert!(api.remove_record(h(0x30), "PIPES"));
    assert_eq!(read(&api), None);
    assert_eq!(host.join().unwrap().len(), 5);
}

/// The removed object is not in the plugin's copy of the drawing: it was an
/// attribute inside its block reference, so the copy is out of date.
#[test]
fn removing_a_nested_object_fetches_the_drawing_again() {
    let (client, host) = connect();
    let mut api = proxy(&client);
    let mut after = Document::new();
    let added = after.add_entity(point(0, 1.0)).unwrap();
    let document = |doc: &Document| PluginResponse::Document(Box::new(doc.clone()));
    let host = host_that_answers(
        host,
        vec![document(&Document::new()), PluginResponse::Bool(true), document(&after)],
    );
    assert!(api.document().get_entity(added).is_none());
    assert!(api.remove_entity(h(0x9999)));
    assert!(api.document().get_entity(added).is_some());
    host.join().unwrap();
}

/// The reader opens the drawing's shared view once; without a view, or with
/// one that cannot be opened, it reads an empty drawing.
#[test]
fn the_document_reader_reads_the_shared_view() {
    let mut doc = Document::new();
    let handle = doc.add_entity(point(0, 1.5)).unwrap();
    let mut store = DocumentSnapshotStore::<DocumentViewData>::new(1, 1 << 20).unwrap();
    store.publish(&DocumentViewData::from(&doc)).unwrap();
    let view = PluginResponse::DocumentView {
        path: store.path().to_string_lossy().into_owned(),
        version: store.version(),
    };

    let (client, host) = connect();
    let api = proxy(&client);
    let refused = PluginResponse::Error("shared document view unavailable".into());
    let host = host_that_answers(host, vec![refused, view]);
    assert_eq!(api.document_reader().entity_count(), 0);
    let mut seen = Vec::new();
    api.document_reader().for_each_entity(&mut |entity| {
        let place = entity.point.map(|p| (p.x, p.y, p.z));
        seen.push((entity.handle, entity.kind, entity.layer_name.to_string(), place));
    });
    let place = Some((1.5, 2.0, 3.0));
    assert_eq!(seen, [(handle, ReaderEntityKind::Point, "0".to_string(), place)]);
    let layer = doc.layers.iter().next().unwrap();
    assert_eq!(api.document_reader().layer_name(layer.handle), Some(layer.name.as_str()));
    assert_eq!(host.join().unwrap().len(), 2);

    let (client, host) = connect();
    let api = proxy(&client);
    let gone = PluginResponse::DocumentView { path: "/no/such/view".into(), version: 1 };
    let host = host_that_answers(host, vec![gone]);
    let reader = api.document_reader();
    reader.for_each_entity(&mut |entity| panic!("{:?} in an empty drawing", entity.handle));
    assert_eq!((reader.entity_count(), reader.layer_name(h(1))), (0, None));
    assert_eq!(reader.app_id_name(h(1)), None);
    host.join().unwrap();
}

/// The view of a drawing is kept while its file is there, and asked for again
/// when the file is gone, the plugin closed it or means another drawing.
#[test]
fn a_view_is_asked_for_again_when_it_is_no_longer_good() {
    let first = DocumentSnapshotStore::<DocumentViewData>::new(1, 4096).unwrap();
    let second = DocumentSnapshotStore::<DocumentViewData>::new(2, 4096).unwrap();
    let path = |store: &DocumentSnapshotStore<DocumentViewData>| {
        store.path().to_string_lossy().into_owned()
    };
    let (path_1, path_2) = (path(&first), path(&second));
    let view = |path: &str, version| PluginResponse::DocumentViewV4 { path: path.into(), version };
    let (client, host) = connect();
    let mut api = proxy(&client);
    let host = host_that_answers(
        host,
        vec![
            view(&path_1, 1),
            view("/outgrown", 2),
            view(&path_2, 3),
            PluginResponse::Ok,
            PluginResponse::Error("V4 shared document view unavailable".into()),
        ],
    );
    let seen = |api: &mut V4PluginHostApi, tab| {
        api.document_view_v4(tab).map(|info| (info.path, info.version))
    };
    assert_eq!(seen(&mut api, 1), Some((path_1.clone(), 1)));
    assert_eq!(seen(&mut api, 1), Some((path_1, 1)));
    assert_eq!(seen(&mut api, 2), Some(("/outgrown".into(), 2)));
    assert_eq!(seen(&mut api, 2), Some((path_2, 3)));
    api.close_document_view_v4(2);
    assert_eq!(seen(&mut api, 2), None);
    let asked: Vec<_> = host.join().unwrap().into_iter().map(|(_, request)| request).collect();
    let open = |tab| format!("{:?}", PluginRequest::OpenDocumentViewV4 { tab_id: tab });
    let close = format!("{:?}", PluginRequest::CloseDocumentViewV4 { tab_id: 2 });
    assert_eq!(asked, [open(1), open(2), open(2), close, open(2)]);
}

/// A selection change overtakes what waits and replaces an older one; the
/// other notifications keep their order.
#[test]
fn the_newest_selection_is_heard_first() {
    let (client, mut host) = connect();
    let mut api = proxy(&client);
    let opened = |tab_id| HostNotification::DocumentOpened { tab_id };
    let selected = |handle| HostNotification::SelectionChangedV4 {
        tab_id: 1,
        handles: vec![h(handle)],
    };
    let sent = [opened(1), selected(0x30), opened(2), selected(0x31), opened(3)];
    for (n, payload) in sent.into_iter().enumerate() {
        let envelope = NotificationEnvelope { command_id: Some(n as u64), payload };
        send(&mut host, &HostToPluginV4::Notification(envelope)).unwrap();
    }
    // The frames are read in order, so with this one all others have come.
    let last = HostToPluginV4::Request { id: 70, payload: HostRequest::GetManifest };
    send(&mut host, &last).unwrap();
    let RunnerFrame::Request { id, payload } = client.recv_runner_frame().unwrap();
    assert!(id == 70 && matches!(payload, HostRequest::GetManifest));

    assert_eq!(api.try_recv_notification(), Some((Some(3), selected(0x31))));
    assert_eq!(api.try_recv_notification(), Some((Some(0), opened(1))));
    assert_eq!(client.try_recv_notification(), Some((Some(2), opened(2))));
    assert_eq!(client.try_recv_notification(), Some((Some(4), opened(3))));
    assert_eq!(client.try_recv_notification(), None);
}

/// The answers and notifications of a plugin reach the host as they are.
#[test]
fn answers_and_notifications_reach_the_host() {
    let (client, mut host) = connect();
    let mut api = proxy(&client);
    client.send_response(12, HostResponse::Text("Pick a pipe".into())).unwrap();
    client.notify_plugin(None, PluginNotification::ChannelReady);
    let progress = PluginNotification::Progress { percent: 40 };
    api.notify_plugin(Some(4), progress.clone());
    match recv::<PluginToHostV4>(&mut host).unwrap() {
        PluginToHostV4::Response { id: 12, payload: HostResponse::Text(prompt) } => {
            assert_eq!(prompt, "Pick a pipe")
        }
        other => panic!("{other:?}"),
    }
    let mut heard = || match recv::<PluginToHostV4>(&mut host).unwrap() {
        PluginToHostV4::Notification(envelope) => (envelope.command_id, envelope.payload),
        other => panic!("{other:?}"),
    };
    assert_eq!(heard(), (None, PluginNotification::ChannelReady));
    assert_eq!(heard(), (Some(4), progress));
}

struct Prompting(&'static str);

impl InteractiveCommand for Prompting {
    fn prompt(&self) -> String {
        self.0.into()
    }
    fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
        CommandStep::Done
    }
}

/// The host names a running command by the number it was started with, so two
/// commands of one plugin have two.
#[test]
fn each_interactive_command_has_a_number_of_its_own() {
    let (client, host) = connect();
    let commands = Rc::new(RefCell::new(HashMap::new()));
    let mut api = client.plugin_host_api(6, Rc::clone(&commands));
    let host = host_that_answers(host, vec![PluginResponse::Ok, PluginResponse::Ok]);
    api.start_interactive(Box::new(Prompting("first")));
    api.start_interactive(Box::new(Prompting("second")));
    assert_eq!(api.tab_index(), 6);
    let started = |command_id| format!("{:?}", PluginRequest::StartInteractive { command_id });
    let asked: Vec<_> = host.join().unwrap().into_iter().map(|(_, request)| request).collect();
    assert_eq!(asked, [started(1), started(2)]);
    let commands = commands.borrow();
    assert_eq!(commands.len(), 2);
    assert_eq!((commands[&1].prompt(), commands[&2].prompt()), ("first".into(), "second".into()));
}

/// An operation's verdict comes back item by item; a request without an item
/// is refused before it is sent.
#[test]
fn an_operation_is_checked_before_it_is_sent() {
    let request = |items| OpRequest {
        request_id: 5,
        op_id: "ops.catalog@1".into(),
        undo: None,
        apply: OpApply::AllOrNothing,
        items,
    };
    let verdict = || OpResponse {
        request_id: 5,
        results: vec![OpItemResult {
            item_id: 1,
            outcome: OpItemOutcome::Applied { summary_json: "{\"ops\":[]}".into() },
        }],
        undo_step: None,
    };
    let (client, host) = connect();
    let mut api = proxy(&client);
    let host = host_that_answers(
        host,
        vec![PluginResponse::OpResult(Box::new(verdict())), PluginResponse::Ok],
    );
    assert!(api.op_invoke(&request(vec![])).is_err());
    let one = request(vec![OpItem { item_id: 1, args_json: "{}".into() }]);
    assert_eq!(api.op_invoke(&one), Ok(verdict()));
    assert!(api.op_invoke(&one).is_err_and(|reason| reason.contains("unexpected")));
    assert_eq!(host.join().unwrap().len(), 2);
}
