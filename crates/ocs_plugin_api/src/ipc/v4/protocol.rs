//! V4 wire frames and envelope types.
//!
//! V4 replaces the simple request/response pipe with a multiplexed frame layer.
//! Every request and response carries a monotonically increasing correlation
//! `id` so a plugin can send/receive out of order. Notifications carry an
//! optional `command_id` so a plugin can associate a host notification with the
//! long-running command that caused it.
//!
//! The two frame enums are:
//!
//! - [`HostToPluginV4`] — host → runner requests, responses to runner requests,
//!   and host notifications.
//! - [`PluginToHostV4`] — runner → host requests, responses to host requests,
//!   and plugin notifications.
//!
//! Notifications are wrapped in [`NotificationEnvelope`] and are best-effort:
//! a process that fails to accept a notification is logged and skipped, but the
//! connection stays alive. Unknown host-notification discriminants deserialize
//! to [`crate::host::HostNotification::Unknown`] so newer host notifications do
//! not break older plugins.

use serde::{Deserialize, Serialize};

use crate::host::{HostNotification, PluginNotification};
use crate::ipc::protocol::{HostRequest, HostResponse, PluginRequest, PluginResponse};

/// Protocol version carried in the V4 handshake.
pub const V4_PROTOCOL_VERSION: u32 = 4;

/// Best-effort notification envelope carrying an optional command correlation
/// ID in addition to the typed payload.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NotificationEnvelope<T> {
    pub command_id: Option<u64>,
    pub payload: T,
}

/// Messages sent from the host to the plugin runner on the V4 socket.
#[derive(Debug, Serialize, Deserialize)]
#[allow(clippy::large_enum_variant)]
pub enum HostToPluginV4 {
    Request { id: u64, payload: HostRequest },
    Response { id: u64, payload: PluginResponse },
    Notification(NotificationEnvelope<HostNotification>),
}

/// Messages sent from the plugin runner to the host on the V4 socket.
#[derive(Debug, Serialize, Deserialize)]
#[allow(clippy::large_enum_variant)]
pub enum PluginToHostV4 {
    Request {
        id: u64,
        tab_id: Option<u64>,
        payload: PluginRequest,
    },
    Response {
        id: u64,
        payload: HostResponse,
    },
    Notification(NotificationEnvelope<PluginNotification>),
}

#[cfg(all(test, feature = "host"))]
mod tests {
    use super::*;
    use crate::host::LogLevel;

    #[test]
    fn v4_frame_roundtrip() {
        let frame = HostToPluginV4::Notification(NotificationEnvelope {
            command_id: Some(7),
            payload: HostNotification::InputLine {
                line: "hello".to_string(),
            },
        });
        let bytes = bincode::serialize(&frame).unwrap();
        let got: HostToPluginV4 = bincode::deserialize(&bytes).unwrap();
        match got {
            HostToPluginV4::Notification(env) => {
                assert_eq!(env.command_id, Some(7));
                assert_eq!(
                    env.payload,
                    HostNotification::InputLine {
                        line: "hello".to_string()
                    }
                );
            }
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn command_state_notification_roundtrips() {
        let notification = HostNotification::CommandStateChanged {
            tab_id: 42,
            command: Some("LINE".to_owned()),
        };
        let bytes = bincode::serialize(&notification).unwrap();
        let decoded: HostNotification = bincode::deserialize(&bytes).unwrap();
        assert_eq!(decoded, notification);
        let stopped = HostNotification::CommandStateChanged {
            tab_id: 42,
            command: None,
        };
        let bytes = bincode::serialize(&stopped).unwrap();
        let decoded: HostNotification = bincode::deserialize(&bytes).unwrap();
        assert_eq!(decoded, stopped);
        let changed = HostNotification::DrawingChanged {
            tab_id: 42,
            epoch: 7,
        };
        let bytes = bincode::serialize(&changed).unwrap();
        let decoded: HostNotification = bincode::deserialize(&bytes).unwrap();
        assert_eq!(decoded, changed);
    }

    #[test]
    fn command_request_and_outcome_roundtrip() {
        use crate::host::{CommandOutcome, CommandRequest};
        for request in [
            CommandRequest::Run {
                line: "LINE 0,0 1,1".into(),
            },
            CommandRequest::Start {
                name: "OFFSET".into(),
            },
            CommandRequest::Point {
                point: [1.0, 2.0, 3.0],
            },
            CommandRequest::Text { text: "2".into() },
            CommandRequest::Token { text: "R".into() },
            CommandRequest::Entity {
                handle: document::Handle::new(9),
                point: [0.0; 3],
            },
            CommandRequest::Selection,
            CommandRequest::Enter,
            CommandRequest::Cancel,
        ] {
            let bytes = bincode::serialize(&PluginRequest::RunCommand {
                request: request.clone(),
            })
            .unwrap();
            assert!(
                matches!(bincode::deserialize::<PluginRequest>(&bytes).unwrap(),
                PluginRequest::RunCommand { request: decoded } if decoded == request)
            );
        }
        let outcome = CommandOutcome {
            status: "waiting_input".into(),
            blocked_by: Some("command".into()),
            command: "OFFSET".into(),
            prompt: "Select object".into(),
            accepts: vec!["entity".into()],
            options: vec!["M".into()],
            entities: 4,
            added: -1,
            unconsumed: vec!["x".into()],
            error: Some("e".into()),
        };
        for result in [Ok(outcome), Err("refused".to_owned())] {
            let bytes = bincode::serialize(&PluginResponse::CommandResult(result.clone())).unwrap();
            assert!(
                matches!(bincode::deserialize::<PluginResponse>(&bytes).unwrap(),
                PluginResponse::CommandResult(decoded) if decoded == result)
            );
        }
    }

    #[test]
    fn table_operation_request_and_response_roundtrip() {
        use crate::host::{LayerConfig, TableOperation};
        for operation in [
            TableOperation::LayerCreate {
                config: LayerConfig {
                    name: "Walls".into(),
                    color: Some(document::types::Color::Index(5)),
                    frozen: Some(true),
                    description: Some("d".into()),
                    ..Default::default()
                },
            },
            TableOperation::LayerModify {
                config: LayerConfig {
                    name: "Walls".into(),
                    off: Some(true),
                    ..Default::default()
                },
            },
            TableOperation::LayerRename {
                from: "A".into(),
                to: "B".into(),
            },
            TableOperation::LayerDelete {
                name: "A".into(),
                erase_objects: true,
            },
            TableOperation::LayerSetCurrent { name: "A".into() },
            TableOperation::TextStyleCreate {
                config: crate::host::TextStyleConfig {
                    name: "T".into(),
                    height: Some(2.5),
                    oblique_angle: Some(0.2),
                    backward: Some(true),
                    ..Default::default()
                },
            },
            TableOperation::TextStyleModify {
                config: crate::host::TextStyleConfig {
                    name: "T".into(),
                    font_file: Some("romans".into()),
                    ..Default::default()
                },
            },
            TableOperation::DimStyleCreate {
                name: "D".into(),
                copy_from: Some("Standard".into()),
                properties: "{\"dimscale\":2}".into(),
            },
            TableOperation::DimStyleModify {
                name: "D".into(),
                properties: "{}".into(),
            },
            TableOperation::StyleRename {
                kind: crate::host::TableStyleKind::Text,
                from: "A".into(),
                to: "B".into(),
            },
            TableOperation::StyleDelete {
                kind: crate::host::TableStyleKind::Dim,
                name: "A".into(),
            },
            TableOperation::StyleSetCurrent {
                kind: crate::host::TableStyleKind::Dim,
                name: "A".into(),
            },
            TableOperation::BlockCreate {
                name: "B".into(),
                entities: vec![document::Handle::new(4), document::Handle::new(5)],
                base_point: [1.0, 2.0, 3.0],
                erase_originals: true,
                description: Some("d".into()),
            },
            TableOperation::BlockModify {
                name: "B".into(),
                description: None,
                explodable: Some(false),
                scale_uniformly: Some(true),
            },
            TableOperation::BlockRename {
                from: "B".into(),
                to: "C".into(),
            },
            TableOperation::BlockDelete { name: "C".into() },
            TableOperation::BlockEntityAdd {
                block: "C".into(),
                entity: document::EntityType::Line(document::entities::Line::new()),
            },
            TableOperation::LinetypeCreate {
                name: "L".into(),
                description: "d".into(),
                pattern: vec![1.0, -1.0],
            },
            TableOperation::LinetypeModify {
                name: "L".into(),
                description: None,
                pattern: Some(vec![2.0, -2.0]),
            },
            TableOperation::LinetypeRename {
                from: "L".into(),
                to: "M".into(),
            },
            TableOperation::LinetypeDelete { name: "M".into() },
            TableOperation::LinetypeLoad {
                definition: "*GAS,Gas ----GAS----\nA,0.5,-0.2,[\"GAS\",Standard,S=0.1,X=-0.1,Y=-0.05],-0.25\n".into(),
            },
            TableOperation::LayoutCreate { name: "S".into() },
            TableOperation::LayoutRename {
                from: "S".into(),
                to: "T".into(),
            },
            TableOperation::LayoutDelete { name: "T".into() },
            TableOperation::LayoutSetCurrent {
                name: "Model".into(),
            },
            TableOperation::LayoutSetPage {
                name: "S".into(),
                paper_size: Some([420.0, 297.0]),
                rotation: Some(90),
                scale: Some([1.0, 50.0]),
            },
            TableOperation::LayoutSetTabOrder {
                names: vec!["T".into(), "S".into()],
            },
            TableOperation::LayoutSetPlotSettings {
                name: "S".into(),
                texts: vec![(4, "ISO_A3_(420.00_x_297.00_MM)".into())],
                reals: vec![(40, 5.0)],
                ints: vec![(73, 1)],
            },
            TableOperation::CustomPropertiesSet {
                properties: vec![("Job".into(), "42".into())],
            },
            TableOperation::LayerViewportColor {
                layers: "String - Sir##,Frame*".into(),
                layout: Some("A3".into()),
                viewports: vec![],
                except: vec![document::Handle::new(0x2A)],
                color: document::types::Color::Index(8),
            },
            TableOperation::BlockUnitsSet {
                name: "Panel".into(),
                units: 6,
            },
            TableOperation::DrawingPropertiesSet {
                title: Some("T".into()),
                subject: None,
                author: Some(String::new()),
                keywords: None,
                comments: None,
                revision_number: Some("2".into()),
                hyperlink_base: None,
                custom: Some(vec![("Job".into(), "42".into())]),
            },
            TableOperation::DrawingOpen {
                path: "C:/Sheets/A-101.dwg".into(),
                layout: Some("A-101".into()),
            },
            TableOperation::BlockVisibilitySet {
                insert: document::Handle::new(0x2B),
                state: "Open".into(),
            },
            TableOperation::BlockParameterSet {
                insert: document::Handle::new(0x2B),
                property: "LENGTH".into(),
                value: "2500".into(),
            },
            TableOperation::GroupCreate {
                name: "Row-1".into(),
                members: vec![document::Handle::new(0x2C), document::Handle::new(0x2D)],
            },
            TableOperation::GroupAppend {
                name: "Row-1".into(),
                members: vec![document::Handle::new(0x2E)],
            },
            TableOperation::DrawingSaveAs {
                path: "C:/Sheets/A-101.rev2.dwg".into(),
            },
            TableOperation::GroupRemove {
                name: "Row-1".into(),
                members: vec![document::Handle::new(0x2C)],
            },
            TableOperation::GroupDelete {
                name: "Row-1".into(),
            },
            TableOperation::CivilPointStylesSet {
                object: document::Handle::new(0x2D),
                style: None,
                label_style: Some(document::Handle::new(0x2E)),
            },
            TableOperation::CivilProfileViewStyleSet {
                view: document::Handle::new(0x2F),
                style: document::Handle::new(0x30),
            },
            TableOperation::CivilTinSurfaceCreate {
                name: "Ground".into(),
                layer: "C-TOPO".into(),
                vertices: vec![[0.0, 0.0, 1.0], [10.0, 0.0, 2.0], [0.0, 10.0, 3.0]],
                triangles: vec![[0, 1, 2]],
                hidden: vec![false],
            },
            TableOperation::CivilAlignmentCreate {
                name: "MC01".into(),
                layer: "C-ROAD".into(),
                start_station: 1000.0,
                vertices: vec![[0.0, 0.0], [0.0, 200.0], [200.0, 200.0]],
                first_arc: None,
                curves: vec![crate::host::CivilAlignmentCurve::Arc { radius: 50.0 }],
            },
            TableOperation::CivilProfileCreate {
                alignment: document::Handle::new(0x31),
                name: "FSL".into(),
                layer: "C-ROAD".into(),
                pvis: vec![[0.0, 10.0], [100.0, 12.0], [200.0, 10.0]],
                curves: vec![crate::host::CivilProfileCurve::Parabola { length: 60.0 }],
            },
            TableOperation::GroupRename {
                name: "*A1".into(),
                new_name: "Row-1".into(),
            },
            TableOperation::CivilSurfaceStyleSet {
                surface: document::Handle::new(0x32),
                style: document::Handle::new(0x33),
            },
            TableOperation::CivilSurfaceContourIntervalsSet {
                style: document::Handle::new(0x33),
                minor: 0.5,
                major: 2.5,
            },
            TableOperation::CivilSurfaceStyleComponentsSet {
                style: document::Handle::new(0x33),
                shown: vec![(1, false), (8, true)],
            },
            TableOperation::CivilStyleDuplicate {
                style: document::Handle::new(0x33),
                name: "Contours 1m".into(),
            },
            TableOperation::CivilAlignmentCreateWithEquations {
                name: "MC02".into(),
                layer: "C-ROAD".into(),
                start_station: 100.0,
                vertices: vec![[0.0, 0.0], [0.0, 100.0]],
                first_arc: None,
                curves: Vec::new(),
                equations: vec![crate::host::CivilStationEquation {
                    along: 50.0,
                    ahead: 130.0,
                    increasing: true,
                }],
            },
            TableOperation::UcsCreate {
                name: "Site".into(),
                origin: [1.0, 2.0, 3.0],
                x_axis: [0.0, 1.0, 0.0],
                y_axis: [-1.0, 0.0, 0.0],
            },
            TableOperation::AppIdCreate { name: "SPM".into() },
            TableOperation::CivilAlignmentStyleSet {
                alignment: document::Handle::new(0x34),
                style: document::Handle::new(0x35),
            },
            TableOperation::CivilProfileStyleSet {
                profile: document::Handle::new(0x36),
                style: document::Handle::new(0x37),
            },
            TableOperation::CivilStyleDisplaySet {
                style: document::Handle::new(0x33),
                components: vec![crate::host::CivilStyleComponent {
                    index: 3,
                    color: Some(document::types::Color::Index(30)),
                    layer: Some("C-TOPO".into()),
                    ..Default::default()
                }],
                marker_kind: Some(34),
                marker_size: None,
            },
            TableOperation::CivilLabelStyleTextSet {
                style: document::Handle::new(0x38),
                component: None,
                height: Some(0.0025),
                color: None,
                orientation: Some(1),
            },
            TableOperation::CivilProfileViewStyleExaggerationSet {
                style: document::Handle::new(0x39),
                exaggeration: 10.0,
            },
        ] {
            let bytes = bincode::serialize(&PluginRequest::TableOperation {
                operation: operation.clone(),
            })
            .unwrap();
            assert!(
                matches!(bincode::deserialize::<PluginRequest>(&bytes).unwrap(),
                PluginRequest::TableOperation { operation: decoded } if decoded == operation)
            );
        }
        for result in [Ok(document::Handle::new(9)), Err("refused".to_owned())] {
            let bytes = bincode::serialize(&PluginResponse::TableResult(result.clone())).unwrap();
            assert!(
                matches!(bincode::deserialize::<PluginResponse>(&bytes).unwrap(),
                PluginResponse::TableResult(decoded) if decoded == result)
            );
        }
    }

    #[test]
    fn solid_operation_request_and_response_roundtrip() {
        use crate::host::{SolidOperation, SolidPrimitive};
        for operation in [
            SolidOperation::Create {
                primitive: SolidPrimitive::Pyramid {
                    center: [1.0, 2.0, 3.0],
                    radius: 4.0,
                    height: 5.0,
                    sides: 6,
                },
                layer: Some("SOLIDS".into()),
            },
            SolidOperation::Transform {
                handle: document::Handle::new(7),
                matrix: [1.0; 16],
            },
            SolidOperation::RegionFromProfile {
                source: document::Handle::new(3),
                layer: None,
                delete_source: true,
            },
            SolidOperation::EmbedPicture {
                path: "p.png".into(),
                origin: [0.0; 3],
                width: 5.0,
                layer: None,
            },
            SolidOperation::Boolean {
                first: document::Handle::new(1),
                second: document::Handle::new(2),
                operation: crate::host::SolidBoolean::Subtract,
                layer: None,
                keep_operands: false,
            },
            SolidOperation::SurfaceFromProfile {
                source: document::Handle::new(4),
                layer: Some("S".into()),
                delete_source: false,
            },
            SolidOperation::Extrude {
                source: document::Handle::new(5),
                direction: [0.0, 0.0, 2.0],
                layer: None,
                delete_source: true,
            },
            SolidOperation::Create {
                primitive: SolidPrimitive::Cone {
                    center: [0.0; 3],
                    base_radius: 0.3,
                    top_radius: 0.1,
                    height: 8.0,
                },
                layer: None,
            },
            SolidOperation::Sweep {
                profile: document::Handle::new(6),
                path: document::Handle::new(7),
                layer: Some("CABLE".into()),
                delete_profile: true,
            },
        ] {
            let bytes = bincode::serialize(&PluginRequest::SolidOperation {
                operation: operation.clone(),
            })
            .unwrap();
            assert!(
                matches!(bincode::deserialize::<PluginRequest>(&bytes).unwrap(),
                PluginRequest::SolidOperation { operation: decoded } if decoded == operation)
            );
        }
        for result in [Ok(document::Handle::new(9)), Err("refused".to_owned())] {
            let bytes = bincode::serialize(&PluginResponse::SolidResult(result.clone())).unwrap();
            assert!(
                matches!(bincode::deserialize::<PluginResponse>(&bytes).unwrap(),
                PluginResponse::SolidResult(decoded) if decoded == result)
            );
        }
    }

    #[test]
    fn xrecord_request_and_response_roundtrip() {
        // The five XRecord request variants (API v8) serialize with their
        // dictionary paths and typed entries, and the responses answer with
        // handles, entries, records and names.
        let entries = vec![
            crate::host::XRecordEntry::string(1, "{\"k\":\"road\"}"),
            crate::host::XRecordEntry::int16(70, 3),
        ];
        let bytes = bincode::serialize(&PluginRequest::CreateXRecord {
            dictionary_path: vec!["CVIFC".to_owned()],
            name: "alpha".to_owned(),
            entries: entries.clone(),
        })
        .unwrap();
        assert!(
            matches!(bincode::deserialize::<PluginRequest>(&bytes).unwrap(),
            PluginRequest::CreateXRecord { dictionary_path, name, entries: decoded } if
                dictionary_path == vec!["CVIFC".to_owned()] && name == "alpha" && decoded == entries)
        );
        let bytes = bincode::serialize(&PluginRequest::ReadXRecord {
            dictionary_path: vec!["CVIFC".to_owned()],
            name: "alpha".to_owned(),
        })
        .unwrap();
        assert!(
            matches!(bincode::deserialize::<PluginRequest>(&bytes).unwrap(),
            PluginRequest::ReadXRecord { dictionary_path, name } if
                dictionary_path == vec!["CVIFC".to_owned()] && name == "alpha")
        );
        let bytes = bincode::serialize(&PluginRequest::UpdateXRecord {
            dictionary_path: vec!["CVIFC".to_owned()],
            name: "alpha".to_owned(),
            entries: entries.clone(),
        })
        .unwrap();
        assert!(
            matches!(bincode::deserialize::<PluginRequest>(&bytes).unwrap(),
            PluginRequest::UpdateXRecord { dictionary_path, name, entries: decoded } if
                dictionary_path == vec!["CVIFC".to_owned()] && name == "alpha" && decoded == entries)
        );
        let bytes = bincode::serialize(&PluginRequest::DeleteXRecord {
            dictionary_path: vec!["CVIFC".to_owned()],
            name: "alpha".to_owned(),
        })
        .unwrap();
        assert!(
            matches!(bincode::deserialize::<PluginRequest>(&bytes).unwrap(),
            PluginRequest::DeleteXRecord { dictionary_path, name } if
                dictionary_path == vec!["CVIFC".to_owned()] && name == "alpha")
        );
        let bytes = bincode::serialize(&PluginRequest::ListXRecords {
            dictionary_path: vec!["CVIFC".to_owned()],
        })
        .unwrap();
        assert!(
            matches!(bincode::deserialize::<PluginRequest>(&bytes).unwrap(),
            PluginRequest::ListXRecords { dictionary_path } if
                dictionary_path == vec!["CVIFC".to_owned()])
        );
        let bytes = bincode::serialize(&PluginResponse::XRecordCreateResult(Ok(
            document::Handle::new(42),
        )))
        .unwrap();
        assert!(
            matches!(bincode::deserialize::<PluginResponse>(&bytes).unwrap(),
            PluginResponse::XRecordCreateResult(Ok(handle)) if handle == document::Handle::new(42))
        );
        let bytes =
            bincode::serialize(&PluginResponse::XRecordEntries(Ok(entries.clone()))).unwrap();
        assert!(
            matches!(bincode::deserialize::<PluginResponse>(&bytes).unwrap(),
            PluginResponse::XRecordEntries(Ok(decoded)) if decoded == entries)
        );
        let bytes = bincode::serialize(&PluginResponse::XRecordUpdateResult(Ok(
            document::Handle::new(42),
        )))
        .unwrap();
        assert!(
            matches!(bincode::deserialize::<PluginResponse>(&bytes).unwrap(),
            PluginResponse::XRecordUpdateResult(Ok(handle)) if handle == document::Handle::new(42))
        );
        let bytes = bincode::serialize(&PluginResponse::XRecordNames(Ok(vec!["alpha".to_owned()])))
            .unwrap();
        assert!(
            matches!(bincode::deserialize::<PluginResponse>(&bytes).unwrap(),
            PluginResponse::XRecordNames(Ok(names)) if names == vec!["alpha".to_owned()])
        );
        let deleted = crate::host::XRecord::named("alpha");
        let bytes =
            bincode::serialize(&PluginResponse::XRecordDeleteResult(Ok(deleted.clone()))).unwrap();
        assert!(
            matches!(bincode::deserialize::<PluginResponse>(&bytes).unwrap(),
            PluginResponse::XRecordDeleteResult(Ok(record)) if record == deleted)
        );
        let bytes = bincode::serialize(&PluginResponse::XRecordEntries(Err(
            "XRecord reads are not supported by this host".to_owned(),
        )))
        .unwrap();
        assert!(
            matches!(bincode::deserialize::<PluginResponse>(&bytes).unwrap(),
            PluginResponse::XRecordEntries(Err(error)) if error.contains("not supported"))
        );
    }

    #[test]
    fn plugin_class_requests_roundtrip() {
        // API v14: the class frames keep the same wire discipline — serialize
        // then deserialize byte-clean, in declared order.
        let class = crate::host::PluginClassDeclaration {
            class_id: "PLUGIN_ALIGN_DISPLAY".to_string(),
            schema_version: 4,
            grip_schema: vec![crate::host::PluginGripSchemaEntry {
                grip_id: 1,
                param_name: "peak_gradient".to_string(),
                drives: None,
            }],
            // API v14: the parameter schema rides the same frame byte-clean.
            parameters: vec![crate::host::PluginClassParameter {
                name: "peak_gradient".to_string(),
                value_kind: crate::host::PluginClassParameterKind::Real,
                editable: true,
            }],
        };
        let bytes = bincode::serialize(&PluginRequest::RegisterPluginClass {
            class: class.clone(),
        })
        .unwrap();
        assert!(
            matches!(bincode::deserialize::<PluginRequest>(&bytes).unwrap(),
            PluginRequest::RegisterPluginClass { class: got } if got == class)
        );
        let instance = crate::host::PluginClassInstance {
            class_id: "PLUGIN_ALIGN_DISPLAY".to_string(),
            schema_version: 4,
            design: crate::host::PluginDisplayDescriptor::ParametricChain(
                crate::host::ParametricChain {
                    plane: crate::host::ParametricPlane::Profile,
                    segments: vec![crate::host::ParametricSegment {
                        def: crate::host::CurveSegmentDef {
                            // slope ramp 0 -> 0.1 over the run (the record's
                            // parabola restated as data).
                            length: 80.0,
                            ramp: crate::host::Ramp::Polynomial {
                                degree: 1,
                                coeffs: [0.0, 0.1, 0.0, 0.0],
                            },
                            cross_slope: None,
                        },
                        start_point: [0.0, 100.0],
                        start_direction: 0.0f64.atan(),
                    }],
                    layer: "PLUGIN_PROFILE".to_string(),
                },
            ),
            tolerance: 1e-3,
            layer: "PLUGIN_PROFILE".to_string(),
            design_record: "PLUGIN_ALIGN_DISPLAY".to_string(),
            selectable_custom: true,
        };
        let bytes = bincode::serialize(&PluginRequest::StagePluginClassInstance {
            instance: instance.clone(),
        })
        .unwrap();
        assert!(
            matches!(bincode::deserialize::<PluginRequest>(&bytes).unwrap(),
            PluginRequest::StagePluginClassInstance { instance: got } if got == instance)
        );

        // v17 bytes end after design_record. The additive bool defaults to
        // false; an explicitly unflagged v18 instance round-trips normally.
        #[derive(serde::Serialize)]
        struct V17PluginClassInstance {
            class_id: String,
            schema_version: u32,
            design: crate::host::PluginDisplayDescriptor,
            tolerance: f64,
            layer: String,
            design_record: String,
        }
        let legacy = V17PluginClassInstance {
            class_id: instance.class_id.clone(),
            schema_version: instance.schema_version,
            design: instance.design.clone(),
            tolerance: instance.tolerance,
            layer: instance.layer.clone(),
            design_record: instance.design_record.clone(),
        };
        let legacy_bytes = bincode::serialize(&legacy).unwrap();
        let decoded: crate::host::PluginClassInstance =
            bincode::deserialize(&legacy_bytes).unwrap();
        assert!(!decoded.selectable_custom);
        let mut unflagged = instance.clone();
        unflagged.selectable_custom = false;
        let unflagged_bytes = bincode::serialize(&unflagged).unwrap();
        assert_eq!(unflagged_bytes.len(), legacy_bytes.len() + 1);
        assert_eq!(
            bincode::deserialize::<crate::host::PluginClassInstance>(&unflagged_bytes).unwrap(),
            unflagged
        );
        let mut v17_request_bytes = bincode::serialize(&PluginRequest::StagePluginClassInstance {
            instance: unflagged.clone(),
        })
        .unwrap();
        assert_eq!(v17_request_bytes.pop(), Some(0));
        assert!(matches!(
            bincode::deserialize::<PluginRequest>(&v17_request_bytes).unwrap(),
            PluginRequest::StagePluginClassInstance { instance: got }
                if got == unflagged && !got.selectable_custom
        ));

        let bytes = bincode::serialize(&PluginResponse::RegisterPluginClassResult(Ok(()))).unwrap();
        assert!(matches!(
            bincode::deserialize::<PluginResponse>(&bytes).unwrap(),
            PluginResponse::RegisterPluginClassResult(Ok(()))
        ));
        let bytes = bincode::serialize(&PluginResponse::StagePluginClassInstanceResult(Ok(vec![
            document::Handle::new(0x51),
        ])))
        .unwrap();
        assert!(
            matches!(bincode::deserialize::<PluginResponse>(&bytes).unwrap(),
            PluginResponse::StagePluginClassInstanceResult(Ok(handles)) if handles.len() == 1)
        );
        let bytes = bincode::serialize(&PluginResponse::StagePluginClassInstanceResult(Err(
            "class not registered in this session".to_owned(),
        )))
        .unwrap();
        assert!(matches!(
            bincode::deserialize::<PluginResponse>(&bytes).unwrap(),
            PluginResponse::StagePluginClassInstanceResult(Err(_))
        ));
        // The descriptor hook rides the v11 response additively: the
        // default round-trips as None, and a set descriptor survives.
        let bytes = bincode::serialize(&crate::host::CustomGripResponse::default()).unwrap();
        assert!(
            matches!(
                bincode::deserialize::<crate::host::CustomGripResponse>(&bytes)
                    .unwrap()
                    .descriptor,
                None
            ),
            "a default response stays descriptor-free"
        );
        let bytes = bincode::serialize(&crate::host::CustomGripResponse {
            preview: Vec::new(),
            live_entities: Vec::new(),
            descriptor: Some(crate::host::PluginDisplayDescriptor::ParametricChain(
                crate::host::ParametricChain {
                    plane: crate::host::ParametricPlane::Plan,
                    segments: Vec::new(),
                    layer: String::new(),
                },
            )),
            descriptor_tolerance: None,
        })
        .unwrap();
        assert!(
            matches!(
                bincode::deserialize::<crate::host::CustomGripResponse>(&bytes)
                    .unwrap()
                    .descriptor,
                Some(crate::host::PluginDisplayDescriptor::ParametricChain(_))
            ),
            "the descriptor hook survives the wire"
        );
    }

    #[test]
    fn class_instance_properties_request_and_response_roundtrip() {
        // The read half of the session's properties pair rides the wire
        // additively: a stamped handle in, the declared rows (or the strict
        // refusal) out.
        let bytes = bincode::serialize(&PluginRequest::PluginClassInstanceProperties {
            handle: document::Handle::new(11),
        })
        .unwrap();
        assert!(
            matches!(bincode::deserialize::<PluginRequest>(&bytes).unwrap(),
            PluginRequest::PluginClassInstanceProperties { handle } if handle == document::Handle::new(11))
        );
        let bytes = bincode::serialize(&PluginResponse::PluginClassInstancePropertiesResult(Ok(
            vec![crate::host::PluginClassParameterRow {
                name: "peak_gradient".to_string(),
                value_kind: crate::host::PluginClassParameterKind::Real,
                editable: true,
                value: Some("0.09".to_string()),
            }],
        )))
        .unwrap();
        assert!(
            matches!(bincode::deserialize::<PluginResponse>(&bytes).unwrap(),
            PluginResponse::PluginClassInstancePropertiesResult(Ok(rows))
                if rows.len() == 1
                    && rows[0].name == "peak_gradient"
                    && rows[0].value_kind == crate::host::PluginClassParameterKind::Real
                    && rows[0].editable
                    && rows[0].value.as_deref() == Some("0.09"))
        );
        let bytes = bincode::serialize(&PluginResponse::PluginClassInstancePropertiesResult(Err(
            "entity carries the class stamp without its schema version".to_owned(),
        )))
        .unwrap();
        assert!(
            matches!(bincode::deserialize::<PluginResponse>(&bytes).unwrap(),
            PluginResponse::PluginClassInstancePropertiesResult(Err(msg))
                if msg == "entity carries the class stamp without its schema version")
        );
    }

    #[test]
    fn entity_bounds_request_and_response_roundtrip() {
        let mut text = document::entities::Text::with_value("HI", document::types::Vector3::ZERO);
        text.height = 2.5;
        let bytes = bincode::serialize(&PluginRequest::EntityBounds {
            entity: Box::new(document::EntityType::Text(Box::new(text))),
        })
        .unwrap();
        assert!(matches!(
            bincode::deserialize::<PluginRequest>(&bytes).unwrap(),
            PluginRequest::EntityBounds { entity }
                if matches!(entity.as_ref(), document::EntityType::Text(t) if t.value == "HI")
        ));

        let expected = ([0.0, -0.5, 0.0], [4.2, 2.5, 0.0]);
        let bytes = bincode::serialize(&PluginResponse::EntityBounds(Ok(Some(expected)))).unwrap();
        assert!(matches!(
            bincode::deserialize::<PluginResponse>(&bytes).unwrap(),
            PluginResponse::EntityBounds(Ok(Some(got))) if got == expected
        ));

        let bytes = bincode::serialize(&PluginResponse::EntityBounds(Ok(None))).unwrap();
        assert!(matches!(
            bincode::deserialize::<PluginResponse>(&bytes).unwrap(),
            PluginResponse::EntityBounds(Ok(None))
        ));

        let bytes = bincode::serialize(&PluginResponse::EntityBounds(Err(
            "unsupported".to_owned(),
        )))
        .unwrap();
        assert!(matches!(
            bincode::deserialize::<PluginResponse>(&bytes).unwrap(),
            PluginResponse::EntityBounds(Err(msg)) if msg == "unsupported"
        ));
    }

    #[test]
    fn plugin_notification_roundtrip() {
        let frame = PluginToHostV4::Notification(NotificationEnvelope {
            command_id: None,
            payload: PluginNotification::Log {
                level: LogLevel::Info,
                text: "hi".to_string(),
            },
        });
        let bytes = bincode::serialize(&frame).unwrap();
        let got: PluginToHostV4 = bincode::deserialize(&bytes).unwrap();
        match got {
            PluginToHostV4::Notification(env) => {
                assert_eq!(env.command_id, None);
                assert_eq!(
                    env.payload,
                    PluginNotification::Log {
                        level: LogLevel::Info,
                        text: "hi".to_string()
                    }
                );
            }
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn reference_only_request_and_response_roundtrip() {
        // The V9 request marks an entity reference-only and the response
        // carries the operation's outcome.
        let bytes = bincode::serialize(&PluginRequest::SetReferenceOnly {
            handle: document::Handle::new(0x2A),
            reference_only: true,
        })
        .unwrap();
        assert!(
            matches!(bincode::deserialize::<PluginRequest>(&bytes).unwrap(),
            PluginRequest::SetReferenceOnly { handle, reference_only } if
                handle == document::Handle::new(0x2A) && reference_only)
        );
        let bytes = bincode::serialize(&PluginRequest::SetReferenceOnly {
            handle: document::Handle::new(0x2A),
            reference_only: false,
        })
        .unwrap();
        assert!(matches!(
            bincode::deserialize::<PluginRequest>(&bytes).unwrap(),
            PluginRequest::SetReferenceOnly {
                reference_only: false,
                ..
            }
        ));
        let bytes = bincode::serialize(&PluginResponse::SetReferenceOnlyResult(Ok(()))).unwrap();
        assert!(matches!(
            bincode::deserialize::<PluginResponse>(&bytes).unwrap(),
            PluginResponse::SetReferenceOnlyResult(Ok(()))
        ));
        let bytes = bincode::serialize(&PluginResponse::SetReferenceOnlyResult(Err(
            "entity is on a locked layer".to_owned(),
        )))
        .unwrap();
        assert!(
            matches!(bincode::deserialize::<PluginResponse>(&bytes).unwrap(),
            PluginResponse::SetReferenceOnlyResult(Err(error)) if error == "entity is on a locked layer")
        );
    }

    #[test]
    fn parametric_chain_requests_roundtrip() {
        // The V14 declared-chain payload survives one bincode hop intact:
        // the ramp data, the continuity fields, and the sampled answer's
        // shape.
        let chain = crate::host::ParametricChain {
            plane: crate::host::ParametricPlane::Plan,
            segments: vec![crate::host::ParametricSegment {
                def: crate::host::CurveSegmentDef {
                    // curvature ramp 0 -> -1/300 over the arc (the record's
                    // straight-to-circle spiral restated as data).
                    length: 60.0,
                    ramp: crate::host::Ramp::Polynomial {
                        degree: 1,
                        coeffs: [0.0, -1.0 / 300.0, 0.0, 0.0],
                    },
                    cross_slope: None,
                },
                start_point: [40.0, 0.0],
                start_direction: 0.0,
            }],
            layer: "PLUGIN_DISPLAY".to_string(),
        };
        let bytes = bincode::serialize(&PluginRequest::StageParametricChain {
            reference_name: "align-1".to_string(),
            chain: chain.clone(),
            tolerance: 1e-3,
        })
        .unwrap();
        assert!(
            matches!(bincode::deserialize::<PluginRequest>(&bytes).unwrap(),
            PluginRequest::StageParametricChain { reference_name, chain: got, tolerance }
                if reference_name == "align-1" && got == chain && tolerance == 1e-3)
        );
        let bytes = bincode::serialize(&PluginRequest::SampleParametric {
            chain: chain.clone(),
            s: 30.0,
        })
        .unwrap();
        assert!(
            matches!(bincode::deserialize::<PluginRequest>(&bytes).unwrap(),
            PluginRequest::SampleParametric { chain: got, s } if got == chain && s == 30.0)
        );
        let bytes = bincode::serialize(&PluginResponse::StageParametricChainResult(Ok(vec![
            document::Handle::new(0x2A),
        ])))
        .unwrap();
        assert!(matches!(
            bincode::deserialize::<PluginResponse>(&bytes).unwrap(),
            PluginResponse::StageParametricChainResult(Ok(handles)) if handles.len() == 1
        ));
        let bytes = bincode::serialize(&PluginResponse::StageParametricChainResult(Err(
            "seam segment 1 to 2: not continuous".to_owned(),
        )))
        .unwrap();
        assert!(matches!(
            bincode::deserialize::<PluginResponse>(&bytes).unwrap(),
            PluginResponse::StageParametricChainResult(Err(_))
        ));
        let bytes = bincode::serialize(&PluginResponse::SampleParametricResult(Ok(Some(
            crate::host::ParametricSample {
                point: [100.0, -0.2],
                direction: [0.995, -0.0998],
            },
        ))))
        .unwrap();
        assert!(
            matches!(bincode::deserialize::<PluginResponse>(&bytes).unwrap(),
            PluginResponse::SampleParametricResult(Ok(Some(sample))) if sample.point == [100.0, -0.2])
        );
        let bytes = bincode::serialize(&PluginResponse::SampleParametricResult(Ok(None))).unwrap();
        assert!(matches!(
            bincode::deserialize::<PluginResponse>(&bytes).unwrap(),
            PluginResponse::SampleParametricResult(Ok(None))
        ));

        let request = PluginToHostV4::Request {
            id: 80,
            tab_id: Some(7),
            payload: PluginRequest::ValidateParametricChain {
                chain: chain.clone(),
                tolerance: 1e-3,
            },
        };
        let bytes = bincode::serialize(&request).unwrap();
        match bincode::deserialize::<PluginToHostV4>(&bytes).unwrap() {
            PluginToHostV4::Request {
                id,
                tab_id,
                payload:
                    PluginRequest::ValidateParametricChain {
                        chain: decoded,
                        tolerance,
                    },
            } => {
                assert_eq!(id, 80);
                assert_eq!(tab_id, Some(7));
                assert_eq!(decoded, chain);
                assert_eq!(tolerance, 1e-3);
            }
            other => panic!("unexpected validation request: {other:?}"),
        }
        for (id, result) in [(81, Ok(())), (82, Err("hard-corner seam".to_owned()))] {
            let response = HostToPluginV4::Response {
                id,
                payload: PluginResponse::ValidateParametricChainResult(result.clone()),
            };
            let bytes = bincode::serialize(&response).unwrap();
            assert!(matches!(
                bincode::deserialize::<HostToPluginV4>(&bytes).unwrap(),
                HostToPluginV4::Response {
                    id: decoded_id,
                    payload: PluginResponse::ValidateParametricChainResult(decoded),
                } if decoded_id == id && decoded == result
            ));
        }
    }

    #[test]
    fn unknown_notification_deserializes_as_unknown() {
        // Build a payload with an unknown discriminant (99) followed by some
        // bytes. The custom deserializer should return Unknown(raw_bytes).
        let mut payload = vec![99u8];
        bincode::serialize_into(&mut payload, &"future".to_string()).unwrap();
        let envelope = NotificationEnvelope {
            command_id: Some(1),
            payload: HostNotification::Unknown(payload.clone()),
        };
        let frame = HostToPluginV4::Notification(envelope);
        let bytes = bincode::serialize(&frame).unwrap();
        let got: HostToPluginV4 = bincode::deserialize(&bytes).unwrap();
        match got {
            HostToPluginV4::Notification(env) => match env.payload {
                HostNotification::Unknown(raw) => {
                    assert_eq!(raw[0], 99);
                }
                other => panic!("expected Unknown, got {other:?}"),
            },
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn v27_document_changed_delta_notification_roundtrips() {
        // API v27: the categorized delta rides the same v4 notification
        // discipline as every other variant — a NotificationEnvelope over
        // plain bincode, command id intact, snapshot correlation and the
        // honesty flag preserved. The Unknown passthrough above covers peers
        // that predate the discriminant; this pins the typed path.
        let notification = HostNotification::DocumentChangedDelta {
            tab_id: 12,
            version: 93,
            added: vec![document::Handle::new(0x2A)],
            modified: vec![document::Handle::new(0x2B)],
            deleted: vec![document::Handle::new(0x15)],
            records: vec![(document::Handle::new(0x8A), "CVIFC".to_owned())],
            snapshot: Some(crate::host::DocumentDeltaSnapshot {
                version: 93,
                generation: 2,
            }),
            full_refresh_required: true,
        };
        let frame = HostToPluginV4::Notification(NotificationEnvelope {
            command_id: Some(77),
            payload: notification.clone(),
        });
        let bytes = bincode::serialize(&frame).unwrap();
        let got: HostToPluginV4 = bincode::deserialize(&bytes).unwrap();
        match got {
            HostToPluginV4::Notification(env) => {
                assert_eq!(env.command_id, Some(77));
                assert_eq!(env.payload, notification);
            }
            other => panic!("unexpected: {other:?}"),
        }

        // The no-snapshot boundary (no V4 store open — the legitimate
        // no-consumer case) stays distinguishable from a refresh-forcing one.
        let no_snapshot = HostNotification::DocumentChangedDelta {
            tab_id: 5,
            version: 93,
            added: vec![],
            modified: vec![],
            deleted: vec![],
            records: vec![],
            snapshot: None,
            full_refresh_required: false,
        };
        let bytes = bincode::serialize(&no_snapshot).unwrap();
        let got: HostNotification = bincode::deserialize(&bytes).unwrap();
        assert_eq!(got, no_snapshot);
    }

    #[test]
    fn truncated_document_changed_delta_payload_is_a_decode_error() {
        // Twin of `unknown_notification_deserializes_as_unknown` on the
        // malformed side: a v27 host never sends a delta to a pre-v27 runner,
        // and no payload truncation may silently degrade into a wrong variant
        // either — a frame carrying a shorter tag-15 payload must fail to
        // decode (the length framing of the transport catches it at
        // `recv`; bincode sees short bytes and errors) so the V4 reader
        // policy (connection break, no phantom notification) holds.
        let delta = HostNotification::DocumentChangedDelta {
            tab_id: 12,
            version: 93,
            added: vec![document::Handle::new(0x2A)],
            modified: vec![document::Handle::new(0x2B)],
            deleted: vec![],
            records: vec![],
            snapshot: None,
            full_refresh_required: false,
        };
        let frame = HostToPluginV4::Notification(NotificationEnvelope {
            command_id: Some(77),
            payload: delta,
        });
        let bytes = bincode::serialize(&frame).unwrap();
        assert!(
            bincode::deserialize::<HostToPluginV4>(&bytes).is_ok(),
            "the intact frame decodes"
        );
        for cut in 0..bytes.len() {
            assert!(
                bincode::deserialize::<HostToPluginV4>(&bytes[..cut]).is_err(),
                "a frame cut to {cut} of {} bytes must be a decode error",
                bytes.len()
            );
        }
    }

    #[test]
    fn quad_panel_requests_and_response_roundtrip() {
        // API v15: quad registration frames survive one bincode hop intact;
        // the icon rides the OwnedIconKind encoding (ribbon precedent) and
        // the response keeps one outcome per panel.
        let panels = vec![
            crate::dialog::QuadPanelDef::new("align_tools", "Align")
                .with_applies_to(vec!["LWPOLYLINE".to_owned()])
                .with_item(crate::dialog::QuadItemDef {
                    control_id: "flip".to_owned(),
                    label: "Flip".to_owned(),
                    icon: crate::ribbon::owned::OwnedIconKind::Svg("<svg/>".into()),
                    action: crate::dialog::QuadActionDef::Command("FLIPALIGNED".to_owned()),
                })
                .with_item(crate::dialog::QuadItemDef {
                    control_id: "report".to_owned(),
                    label: "Report".to_owned(),
                    icon: crate::ribbon::owned::OwnedIconKind::Glyph("\u{1F4CA}".to_owned()),
                    action: crate::dialog::QuadActionDef::Callback,
                }),
        ];
        let bytes = bincode::serialize(&PluginRequest::RegisterQuadPanels {
            panels: panels.clone(),
        })
        .unwrap();
        assert!(
            matches!(bincode::deserialize::<PluginRequest>(&bytes).unwrap(),
            PluginRequest::RegisterQuadPanels { panels: got } if got == panels)
        );
        let bytes = bincode::serialize(&PluginRequest::UnregisterQuadPanels {
            panel_ids: vec!["align_tools".to_owned()],
        })
        .unwrap();
        assert!(
            matches!(bincode::deserialize::<PluginRequest>(&bytes).unwrap(),
            PluginRequest::UnregisterQuadPanels { panel_ids } if
                panel_ids == vec!["align_tools".to_owned()])
        );
        let ok = vec![true, false];
        let errors = vec![String::new(), "quad panel refused".to_owned()];
        let bytes = bincode::serialize(&PluginResponse::QuadPanelsRegistered {
            ok: ok.clone(),
            errors: errors.clone(),
        })
        .unwrap();
        assert!(
            matches!(bincode::deserialize::<PluginResponse>(&bytes).unwrap(),
            PluginResponse::QuadPanelsRegistered { ok: got, errors: got_errors } if
                got == ok && got_errors == errors)
        );
    }

    #[test]
    fn quad_action_notification_roundtrips() {
        // API v15: the QuadAction notification keeps the v4 notification
        // discipline — byte-clean roundtrip; the Unknown passthrough covers
        // peers that predate the discriminant.
        let notification = HostNotification::QuadAction {
            panel_id: "align_tools".to_owned(),
            control_id: "flip".to_owned(),
            handles: vec![document::Handle::new(9)],
            type_keys: vec!["LWPOLYLINE".to_owned()],
            pick_point: [1.0, 2.0, 0.0],
        };
        let bytes = bincode::serialize(&notification).unwrap();
        let decoded: HostNotification = bincode::deserialize(&bytes).unwrap();
        assert_eq!(decoded, notification);
        // One hop through the envelope, like PanelAction deliveries ride.
        let frame = HostToPluginV4::Notification(NotificationEnvelope {
            command_id: None,
            payload: notification.clone(),
        });
        let bytes = bincode::serialize(&frame).unwrap();
        let got: HostToPluginV4 = bincode::deserialize(&bytes).unwrap();
        match got {
            HostToPluginV4::Notification(env) => assert_eq!(env.payload, notification),
            other => panic!("unexpected: {other:?}"),
        }
    }
}
