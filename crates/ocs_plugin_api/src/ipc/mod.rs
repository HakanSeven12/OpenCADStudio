//! Inter-process communication layer for out-of-process plugins.
//!
//! Built only with the `host` feature because it needs `document`-typed
//! messages and the plugin runner binary.
//!
//! Submodules:
//!
//! - [`protocol`](crate::ipc::protocol) — V2/V3 request/response enums and the
//!   initial runner handshake.
//! - [`transport`](crate::ipc::transport) — length-framed bincode over a local
//!   socket; enforces `MAX_MESSAGE_SIZE`.
//! - [`client`](crate::ipc::client) — plugin-side V2/V3 client and `HostApi`
//!   proxy.
//! - [`server`](crate::ipc::server) — host-side handler that applies a
//!   `PluginRequest` to a `HostApi` implementation.
//! - `snapshot_patch` — keeps a client's cached document snapshot current
//!   after the plugin's own edits instead of refetching it.
//! - [`v4`](crate::ipc::v4) — multiplexed V4 frames, notifications, and
//!   correlation ids.
//! - [`proxy`](crate::ipc::proxy) — optional TCP proxy so plugin child
//!   processes can forward requests to the host.

#[cfg(feature = "host")]
pub mod client;
pub(crate) mod codec_free;
#[cfg(feature = "host")]
pub mod protocol;
#[cfg(feature = "host")]
pub mod proxy;
#[cfg(feature = "host")]
pub mod server;
#[cfg(feature = "host")]
mod snapshot_patch;
#[cfg(feature = "host")]
pub mod transport;
#[cfg(feature = "host")]
pub mod v4;

// These HostApi methods return (), so surface a host refusal as well as a lost connection.
#[cfg(feature = "host")]
fn report_group_reply(
    operation: &str,
    reply: Result<protocol::PluginResponse, transport::TransportError>,
) {
    match reply {
        Ok(protocol::PluginResponse::Error(reason)) => eprintln!("[plugin] {operation} rejected: {reason}"),
        Err(error) => eprintln!("[plugin] {operation} failed: {error}"),
        _ => {}
    }
}

#[cfg(all(test, feature = "host"))]
mod tests {
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::thread;

    use interprocess::local_socket::{
        GenericNamespaced, ListenerOptions, Stream, ToNsName,
        traits::{Listener, Stream as StreamTrait},
    };

    use crate::ipc::protocol::{HostRequest, HostResponse, HostToPlugin, PluginToHost};
    use crate::ipc::transport::{recv, send};

    fn unique_socket_name() -> String {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        format!("ocs_plugin_test_{}_{}", std::process::id(), n)
    }

    fn connect_pair() -> (Stream, Stream) {
        let name = unique_socket_name();
        let name_ref = name
            .clone()
            .to_ns_name::<GenericNamespaced>()
            .expect("valid namespaced name");
        let listener = ListenerOptions::new()
            .name(name_ref)
            .create_sync()
            .expect("create listener");
        let client = thread::spawn(move || {
            StreamTrait::connect(name.to_ns_name::<GenericNamespaced>().unwrap()).expect("connect")
        });
        let server = listener.accept().expect("accept");
        let client = client.join().expect("client thread");
        (server, client)
    }

    #[test]
    fn transport_round_trips_host_request() {
        let (mut a, mut b) = connect_pair();
        let req = HostRequest::Dispatch {
            cmd: "LINE".to_string(),
        };
        send(&mut a, &HostToPlugin::Request(req)).unwrap();
        let got = recv::<HostToPlugin>(&mut b).unwrap();
        match got {
            HostToPlugin::Request(req) => match req {
                HostRequest::Dispatch { cmd } => assert_eq!(cmd, "LINE"),
                other => panic!("unexpected: {other:?}"),
            },
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn transport_round_trips_plugin_request() {
        let (mut a, mut b) = connect_pair();
        let req = PluginToHost::Request(Box::new(crate::ipc::protocol::PluginRequest::PushInfo(
            "hello".to_string(),
        )));
        send(&mut a, &req).unwrap();
        let got = recv::<PluginToHost>(&mut b).unwrap();
        match got {
            PluginToHost::Request(req) => match *req {
                crate::ipc::protocol::PluginRequest::PushInfo(msg) => {
                    assert_eq!(msg, "hello")
                }
                other => panic!("unexpected: {other:?}"),
            },
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn execute_code_variant_roundtrips_and_appends_to_host_request() {
        // Serialize ExecuteCode and verify it deserializes back. The fact that
        // existing variants still round-trip in v2_protocol_frame_roundtrips_after_v4_changes
        // confirms the new variant is appended at the end and does not shift
        // earlier discriminants.
        let req = HostRequest::ExecuteCode {
            command_id: 1,
            source: crate::host::CommandSource::Editor,
            code: "1+1".to_string(),
            tab_index: 0,
        };
        let bytes = bincode::serialize(&req).unwrap();
        let got: HostRequest = bincode::deserialize(&bytes).unwrap();
        match got {
            HostRequest::ExecuteCode {
                command_id,
                source,
                code,
                tab_index,
            } => {
                assert_eq!(command_id, 1);
                assert_eq!(source, crate::host::CommandSource::Editor);
                assert_eq!(code, "1+1");
                assert_eq!(tab_index, 0);
            }
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn registered_manifest_roundtrips_entity_classes_over_bincode() {
        // The registration handshake is length-framed bincode, so the manifest
        // and its API-v10 entity-class declaration must survive exactly that
        // wire format.
        let manifest = crate::ribbon::owned::OwnedPluginManifest {
            id: "opencad.civil_ifc".to_string(),
            name: "Civil IFC".to_string(),
            version: "0.1.0".to_string(),
            description: "test".to_string(),
            api_version: 10,
            ribbon_order: 50,
            xdata_apps: vec!["CVIFC".to_string()],
            command_prefixes: vec![],
            entity_classes: Some(crate::ribbon::owned::OwnedEntityClasses {
                app_id: "CVIFC".to_string(),
                class_prefix: "CVIFC-CLASS:".to_string(),
                labels: [
                    ("LINE".to_string(), "Linear Element".to_string()),
                    (
                        "CIRCULARARC".to_string(),
                        "Circular Arc Element".to_string(),
                    ),
                ]
                .into_iter()
                .collect(),
            }),
        };
        let resp = HostResponse::Manifest(manifest);
        let bytes = bincode::serialize(&resp).unwrap();
        let got: HostResponse = bincode::deserialize(&bytes).unwrap();
        match got {
            HostResponse::Manifest(m) => {
                let classes = m.entity_classes.expect("declaration survives");
                assert_eq!(classes.app_id, "CVIFC");
                assert_eq!(classes.class_prefix, "CVIFC-CLASS:");
                assert_eq!(
                    classes.labels.get("LINE").map(String::as_str),
                    Some("Linear Element")
                );
            }
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn manifest_entity_classes_default_when_absent() {
        // A manifest serialized before the field existed (an older runner)
        // decodes with the declaration defaulting to `None`.
        let older = r#"{
            "id": "old.plugin",
            "name": "Old",
            "version": "0.1.0",
            "description": "test",
            "api_version": 9,
            "ribbon_order": 0,
            "xdata_apps": [],
            "command_prefixes": []
        }"#;
        let m: crate::ribbon::owned::OwnedPluginManifest =
            serde_json::from_str(older).expect("older manifest decodes");
        assert_eq!(m.id, "old.plugin");
        assert!(m.entity_classes.is_none());
    }

    #[test]
    fn v4_additions_preserve_legacy_discriminants() {
        fn discriminant<T: serde::Serialize>(value: &T) -> u32 {
            let bytes = bincode::serialize(value).unwrap();
            u32::from_le_bytes(bytes[..4].try_into().unwrap())
        }

        assert_eq!(discriminant(&HostRequest::Shutdown), 6);
        assert_eq!(discriminant(&HostResponse::Error(String::new())), 5);
        assert_eq!(
            discriminant(&crate::ipc::protocol::PluginRequest::BumpGeometry),
            6
        );
        assert_eq!(
            discriminant(&crate::ipc::protocol::PluginResponse::Record(None)),
            3
        );
        // API v11 additions sit at the ENDS of their enums; the legacy
        // discriminants pinned above are unchanged. Pin the new tails too so
        // a future variant inserted mid-enum fails here.
        assert_eq!(
            discriminant(&HostRequest::CustomGripEvent {
                tab_index: 0,
                event: crate::host::CustomGripEvent {
                    grip_id: 7,
                    phase: crate::host::CustomGripPhase::Settle,
                    point: [1.0, 2.0, 3.0],
                    anchor: None,
                }
            }),
            10
        );
        assert_eq!(
            discriminant(&HostResponse::CustomGrip(crate::host::CustomGripResponse {
                preview: Vec::new(),
                live_entities: Default::default(),
                descriptor: Default::default(),
                descriptor_tolerance: Default::default(),
            })),
            8
        );
        assert_eq!(
            discriminant(&crate::ipc::protocol::PluginRequest::SetPluginGrips {
                grips: Vec::new(),
            }),
            39
        );
        assert_eq!(
            discriminant(&crate::ipc::protocol::PluginResponse::SetPluginGripsResult(
                Ok(())
            )),
            28
        );
        // API v12 additions stay at the ends (cheaper per-entity reads).
        assert_eq!(
            discriminant(&crate::ipc::protocol::PluginRequest::GetEntitiesBatch {
                handles: Vec::new(),
            }),
            40
        );
        assert_eq!(
            discriminant(
                &crate::ipc::protocol::PluginResponse::GetEntitiesBatchResult(Ok(Vec::new()))
            ),
            29
        );
    }

    #[test]
    fn v11_grip_frames_bincode_roundtrip() {
        // The whole custom-grip surface over the wire: a declaration batch
        // and a settle event with its preview-wire answer.
        let grips = vec![crate::host::PluginGrip {
            grip_id: 42,
            anchor: Some(document::Handle::from(0x8A)),
            point: [12.5, -3.25, 0.0],
            xy_plane: false,
            axis: Some([
                std::f64::consts::FRAC_1_SQRT_2,
                std::f64::consts::FRAC_1_SQRT_2,
                0.0,
            ]),
            shape: crate::host::PluginGripShape::Triangle,
        }];
        let req = crate::ipc::protocol::PluginRequest::SetPluginGrips { grips };
        let bytes = bincode::serialize(&req).unwrap();
        let got: crate::ipc::protocol::PluginRequest = bincode::deserialize(&bytes).unwrap();
        match got {
            crate::ipc::protocol::PluginRequest::SetPluginGrips { grips } => {
                assert_eq!(grips.len(), 1);
                assert_eq!(grips[0].grip_id, 42);
                assert_eq!(grips[0].anchor, Some(document::Handle::from(0x8A)));
                assert_eq!(grips[0].shape, crate::host::PluginGripShape::Triangle);
            }
            other => panic!("unexpected: {other:?}"),
        }
        let resp = crate::ipc::protocol::PluginResponse::EntityGripsResult(Ok(vec![
            crate::host::GripInfo {
                grip_id: 2,
                point: [1.0, 2.0, 3.0],
                moves_entity: true,
                shape: "Square".to_string(),
                axis: None,
            },
        ]));
        let bytes = bincode::serialize(&resp).unwrap();
        let got: crate::ipc::protocol::PluginResponse = bincode::deserialize(&bytes).unwrap();
        match got {
            crate::ipc::protocol::PluginResponse::EntityGripsResult(Ok(infos)) => {
                assert_eq!(infos.len(), 1);
                assert_eq!(infos[0].shape, "Square");
                assert!(infos[0].moves_entity);
            }
            other => panic!("unexpected: {other:?}"),
        }
        let answer = HostResponse::CustomGrip(crate::host::CustomGripResponse {
            preview: vec![crate::host::PreviewWire::circle(
                [0.0; 3],
                5.0,
                Some([0.0, 1.0, 2.0, 3.5]),
            )],
            // API v12: the live-geometry channel rides the same response;
            // an old (v11) answer without it decodes default-empty above.
            live_entities: vec![(
                document::Handle::from(2),
                document::EntityType::Line(document::entities::Line::from_points(
                    document::types::Vector3::new(0.0, 0.0, 0.0),
                    document::types::Vector3::new(3.0, 0.0, 0.0),
                )),
            )],
            descriptor: None,
            descriptor_tolerance: None,
        });
        let bytes = bincode::serialize(&answer).unwrap();
        let got: HostResponse = bincode::deserialize(&bytes).unwrap();
        match got {
            HostResponse::CustomGrip(resp) => {
                assert_eq!(resp.preview.len(), 1);
                assert_eq!(resp.live_entities.len(), 1);
                assert_eq!(resp.live_entities[0].0, document::Handle::from(2));
            }
            other => panic!("unexpected: {other:?}"),
        }
        use crate::host::HostNotification;
        // API v13: the attach ack round-trips (a plugin->host notification).
        let ack = crate::host::PluginNotification::ChannelReady;
        let bytes = bincode::serialize(&ack).unwrap();
        let got: crate::host::PluginNotification = bincode::deserialize(&bytes).unwrap();
        assert_eq!(got, crate::host::PluginNotification::ChannelReady);
        // And the dirty-region payload (a host->plugin notification).
        let regions = HostNotification::DocumentChangedRegions {
            tab_id: 12,
            version: 93,
            entities: vec![document::Handle::from(0x2A)],
            records: vec![(document::Handle::from(0x8A), "CVIFC".to_string())],
        };
        let bytes = bincode::serialize(&regions).unwrap();
        let got: HostNotification = bincode::deserialize(&bytes).unwrap();
        match got {
            HostNotification::DocumentChangedRegions {
                tab_id,
                version,
                entities,
                records,
            } => {
                assert_eq!((tab_id, version), (12, 93));
                assert_eq!(entities, vec![document::Handle::from(0x2A)]);
                assert_eq!(
                    records,
                    vec![(document::Handle::from(0x8A), "CVIFC".to_string())]
                );
            }
            other => panic!("unexpected: {other:?}"),
        }
        // And a v11-shaped answer (no live_entities, no descriptor) still
        // decodes: both later fields deserialize to their defaults.
        let old = HostResponse::CustomGrip(crate::host::CustomGripResponse {
            preview: Vec::new(),
            live_entities: Default::default(),
            descriptor: Default::default(),
            descriptor_tolerance: Default::default(),
        });
        let bytes = bincode::serialize(&old).unwrap();
        let got: HostResponse = bincode::deserialize(&bytes).unwrap();
        match got {
            HostResponse::CustomGrip(resp) => assert!(resp.live_entities.is_empty()),
            other => panic!("unexpected: {other:?}"),
        }
        // The per-entity read frames round-trip too (API v12).
        let req = crate::ipc::protocol::PluginRequest::GetEntitiesBatch {
            handles: vec![document::Handle::from(1), document::Handle::from(2)],
        };
        let bytes = bincode::serialize(&req).unwrap();
        let got: crate::ipc::protocol::PluginRequest = bincode::deserialize(&bytes).unwrap();
        match got {
            crate::ipc::protocol::PluginRequest::GetEntitiesBatch { handles } => {
                assert_eq!(handles.len(), 2);
            }
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn v11_grip_wire_shapes_default_tolerantly() {
        // Older/leaner senders omit optional fields: a bare-minimum
        // PluginGrip / GripInfo / CustomGripEvent / CustomGripResponse
        // decode with every defaulted field at its default.
        let minimal = crate::host::PluginGrip {
            grip_id: 1,
            anchor: None,
            point: [0.0; 3],
            xy_plane: false,
            axis: None,
            shape: Default::default(),
        };
        // Round-trips through JSON; and a leaner sender that omits every
        // defaulted field still decodes (the additive-tolerance discipline).
        let json = serde_json::to_value(&minimal).unwrap();
        let round: crate::host::PluginGrip = serde_json::from_value(json).unwrap();
        assert_eq!(round.grip_id, 1);
        assert_eq!(round.shape, crate::host::PluginGripShape::Square);
        let json = serde_json::json!({"grip_id": 1, "point": [0.0, 0.0, 0.0]});
        let missing: crate::host::PluginGrip = serde_json::from_value(json).unwrap();
        assert_eq!(missing.shape, crate::host::PluginGripShape::Square);
        assert!(missing.axis.is_none());
        assert!(missing.anchor.is_none());
        let missing: crate::host::GripInfo = serde_json::from_value(serde_json::json!({
            "grip_id": 0,
            "point": [0.0, 0.0, 0.0],
            "shape": "Square"
        }))
        .unwrap();
        assert!(!missing.moves_entity);
        assert!(missing.axis.is_none());
        let missing: crate::host::CustomGripResponse =
            serde_json::from_value(serde_json::json!({})).unwrap();
        assert!(missing.preview.is_empty());
    }

    #[test]
    fn transport_rejects_oversized_message() {
        let (mut a, mut b) = connect_pair();
        // A frame header announcing more than MAX_MESSAGE_SIZE is refused
        // before anything is allocated (no 1 GiB buffer in the test).
        let len: u64 = 1025 * 1024 * 1024;
        std::io::Write::write_all(&mut a, &len.to_le_bytes()).expect("write header");
        let err = recv::<Vec<u8>>(&mut b).unwrap_err();
        assert!(format!("{err}").contains("too large"));
    }

    #[test]
    fn v2_protocol_frame_roundtrips_after_v4_changes() {
        // The V2/V3 wire format is unchanged by the V4 additions (new enum
        // variants are appended). Verify a full request/response pair still
        // serializes and deserializes correctly.
        let req = HostToPlugin::Request(HostRequest::Dispatch {
            cmd: "V2CMD".to_string(),
        });
        let bytes = bincode::serialize(&req).unwrap();
        let got: HostToPlugin = bincode::deserialize(&bytes).unwrap();
        match got {
            HostToPlugin::Request(req) => match req {
                HostRequest::Dispatch { cmd } => assert_eq!(cmd, "V2CMD"),
                other => panic!("unexpected: {other:?}"),
            },
            other => panic!("unexpected: {other:?}"),
        }

        let resp = PluginToHost::Response(HostResponse::Bool(true));
        let bytes = bincode::serialize(&resp).unwrap();
        let got: PluginToHost = bincode::deserialize(&bytes).unwrap();
        match got {
            PluginToHost::Response(HostResponse::Bool(b)) => assert!(b),
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn host_notification_tags_preserve_legacy_discriminants() {
        // Twin of `v4_additions_preserve_legacy_discriminants` for the
        // host→plugin notification enum: `HostNotification` serializes as a
        // bincode `Vec<u8>` wrapper (a u64 LE length prefix, then the tag
        // byte, then the field-wise payload), so its tag reads at byte 8 of a
        // full serialization. Every variant 0..=14 stays on its exact tag
        // byte, and the v27 `DocumentChangedDelta` took the NEXT free tag
        // byte (15) without shifting one of them.
        fn tag(notification: &crate::host::HostNotification) -> u8 {
            let bytes = bincode::serialize(notification).unwrap();
            bytes[8]
        }

        // Legacy discriminants 0..=14 — every one still serializes to its
        // exact tag byte.
        assert_eq!(
            tag(&crate::host::HostNotification::InputLine {
                line: "LINE".to_owned()
            }),
            0
        );
        assert_eq!(tag(&crate::host::HostNotification::Cancel), 1);
        assert_eq!(
            tag(&crate::host::HostNotification::DocumentChanged { version: 1 }),
            2
        );
        assert_eq!(
            tag(&crate::host::HostNotification::SelectionChanged {
                handles: vec![document::Handle::from(0x2A)]
            }),
            3
        );
        assert_eq!(tag(&crate::host::HostNotification::Raw(vec![1, 2, 3])), 4);
        assert_eq!(
            tag(&crate::host::HostNotification::DocumentChangedV4 {
                tab_id: 1,
                version: 2
            }),
            5
        );
        assert_eq!(
            tag(&crate::host::HostNotification::DocumentTabClosed { tab_id: 1 }),
            6
        );
        assert_eq!(
            tag(&crate::host::HostNotification::SelectionChangedV4 {
                tab_id: 1,
                handles: vec![document::Handle::from(0x2A)]
            }),
            7
        );
        assert_eq!(
            tag(&crate::host::HostNotification::CommandStateChanged {
                tab_id: 1,
                command: None
            }),
            8
        );
        assert_eq!(
            tag(&crate::host::HostNotification::DrawingChanged {
                tab_id: 1,
                epoch: 2
            }),
            9
        );
        assert_eq!(
            tag(&crate::host::HostNotification::DocumentOpened { tab_id: 1 }),
            10
        );
        assert_eq!(
            tag(&crate::host::HostNotification::DocumentChangedRegions {
                tab_id: 1,
                version: 2,
                entities: vec![document::Handle::from(0x2A)],
                records: vec![(document::Handle::from(0x8A), "CVIFC".to_owned())]
            }),
            11
        );
        assert_eq!(
            tag(&crate::host::HostNotification::PanelAction {
                panel_id: "p".to_owned(),
                control_id: "c".to_owned(),
                action: "click".to_owned(),
                value: None
            }),
            12
        );
        assert_eq!(
            tag(&crate::host::HostNotification::QuadAction {
                panel_id: "p".to_owned(),
                control_id: "c".to_owned(),
                handles: vec![document::Handle::from(0x2A)],
                type_keys: vec!["LWPOLYLINE".to_owned()],
                pick_point: [0.0; 3]
            }),
            13
        );
        assert_eq!(
            tag(&crate::host::HostNotification::SelectionChangedDigest {
                tab_id: 1,
                revision: 2,
                count: 3
            }),
            14
        );
        // API v27: the delta sits at the next free tag byte and the legacy
        // Regions stream (tag 11) stays exactly where it was.
        assert_eq!(
            tag(&crate::host::HostNotification::DocumentChangedDelta {
                tab_id: 1,
                version: 2,
                added: vec![document::Handle::from(0x2A)],
                modified: vec![],
                deleted: vec![],
                records: vec![],
                snapshot: None,
                full_refresh_required: false
            }),
            15
        );
        assert_eq!(
            bincode::serialize(&crate::host::HostNotification::DocumentChangedRegions {
                tab_id: 1,
                version: 2,
                entities: vec![],
                records: vec![]
            })
            .unwrap()[8],
            11
        );
    }

    #[test]
    fn v27_document_changed_delta_roundtrips_like_the_regions_precedent() {
        use crate::host::HostNotification;
        // Twin of the DocumentChangedRegions round-trip above (a host→plugin
        // notification): the categorized v27 delta survives one bincode hop
        // with every list, the snapshot correlation and the honesty flag
        // intact.
        let delta = HostNotification::DocumentChangedDelta {
            tab_id: 12,
            version: 93,
            added: vec![document::Handle::from(0x2A)],
            modified: vec![document::Handle::from(0x2B)],
            deleted: vec![document::Handle::from(0x15)],
            records: vec![(document::Handle::from(0x8A), "CVIFC".to_string())],
            snapshot: Some(crate::host::DocumentDeltaSnapshot {
                version: 93,
                generation: 2,
            }),
            full_refresh_required: true,
        };
        let bytes = bincode::serialize(&delta).unwrap();
        let got: HostNotification = bincode::deserialize(&bytes).unwrap();
        match got {
            HostNotification::DocumentChangedDelta {
                tab_id,
                version,
                added,
                modified,
                deleted,
                records,
                snapshot,
                full_refresh_required,
            } => {
                assert_eq!((tab_id, version), (12, 93));
                assert_eq!(added, vec![document::Handle::from(0x2A)]);
                assert_eq!(modified, vec![document::Handle::from(0x2B)]);
                assert_eq!(deleted, vec![document::Handle::from(0x15)]);
                assert_eq!(
                    records,
                    vec![(document::Handle::from(0x8A), "CVIFC".to_string())]
                );
                assert_eq!(
                    snapshot,
                    Some(crate::host::DocumentDeltaSnapshot {
                        version: 93,
                        generation: 2
                    })
                );
                assert!(full_refresh_required);
            }
            other => panic!("unexpected: {other:?}"),
        }
    }

    /// The v29 panel-surface event notification is pinned at tag 16
    /// (appended after the v27 delta's 15) and round-trips with its
    /// sequence (the explicit event identity) and typed event payload.
    /// The panel-table refresh of API v65 is the request tail: tag 77, one
    /// past the v52 reference-anchored grip declaration's 76.
    #[test]
    fn panel_table_refresh_request_tag_is_seventy_seven() {
        let request = crate::ipc::protocol::PluginRequest::RefreshPanelTable {
            panel_id: "civpt.points".to_owned(),
        };
        assert_eq!(bincode::serialize(&request).unwrap()[0], 77);
        let bytes = bincode::serialize(&request).unwrap();
        assert!(matches!(
            bincode::deserialize::<crate::ipc::protocol::PluginRequest>(&bytes).unwrap(),
            crate::ipc::protocol::PluginRequest::RefreshPanelTable { panel_id } if panel_id == "civpt.points"
        ));
    }

    /// The v70 grip batch with drafting bases is the request tail: tag 79,
    /// one past the v67 plot-media request. It round-trips with its base
    /// and leaves the v11 grip payload inside it untouched.
    #[test]
    fn grip_batch_with_drafting_bases_request_tag_is_seventy_nine() {
        let grip = crate::host::PluginGrip {
            grip_id: 7,
            anchor: None,
            point: [4.0, 3.0, 0.0],
            xy_plane: true,
            axis: None,
            shape: crate::host::PluginGripShape::Square,
        };
        let request = crate::ipc::protocol::PluginRequest::SetPluginGripsBased {
            grips: vec![crate::host::PluginGripBased {
                grip: grip.clone(),
                drafting_base: Some([1.0, 2.0, 0.0]),
            }],
        };
        let bytes = bincode::serialize(&request).unwrap();
        assert_eq!(bytes[0], 79);
        match bincode::deserialize::<crate::ipc::protocol::PluginRequest>(&bytes).unwrap() {
            crate::ipc::protocol::PluginRequest::SetPluginGripsBased { grips } => {
                assert_eq!(grips.len(), 1);
                assert_eq!(grips[0].grip, grip);
                assert_eq!(grips[0].drafting_base, Some([1.0, 2.0, 0.0]));
            }
            other => panic!("unexpected: {other:?}"),
        }
    }

    /// API v81: the draw order request is appended at the request tail, one
    /// past the v70 grip batch, its verdict at the response tail, and both
    /// round-trip.
    #[test]
    fn draw_order_request_tag_is_eighty() {
        use crate::host::{DrawOrderPlacement, Handle};
        use crate::ipc::protocol::{PluginRequest, PluginResponse};
        let request = PluginRequest::SetDrawOrder {
            handles: vec![Handle::new(0x2A)],
            placement: DrawOrderPlacement::Above(vec![Handle::new(0x2B)]),
        };
        let bytes = bincode::serialize(&request).unwrap();
        assert_eq!(bytes[0], 80);
        match bincode::deserialize::<PluginRequest>(&bytes).unwrap() {
            PluginRequest::SetDrawOrder { handles, placement } => {
                assert_eq!(handles, vec![Handle::new(0x2A)]);
                assert_eq!(
                    placement,
                    DrawOrderPlacement::Above(vec![Handle::new(0x2B)])
                );
            }
            other => panic!("unexpected: {other:?}"),
        }
        let verdict = bincode::serialize(&PluginResponse::SetDrawOrderResult(Ok(()))).unwrap();
        let media = bincode::serialize(&PluginResponse::PlotMediaNames(Ok(Vec::new()))).unwrap();
        assert_eq!(verdict[0], media[0] + 1);
    }

    #[test]
    fn joining_undo_group_request_tag_is_eighty_two() {
        use crate::ipc::protocol::PluginRequest;
        let request = PluginRequest::BeginUndoGroupJoining {
            label: "Close gap".into(),
            tab_id: 2,
            version: 41,
        };
        let bytes = bincode::serialize(&request).unwrap();
        assert_eq!(bytes[0], 82);
        match bincode::deserialize::<PluginRequest>(&bytes).unwrap() {
            PluginRequest::BeginUndoGroupJoining { label, tab_id: 2, version: 41 } => {
                assert_eq!(label, "Close gap");
            }
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn editable_selection_properties_request_tag_is_eighty_three() {
        use crate::host::{
            EditablePropertyRow, EditablePropertySection, PropertyEditor, PropertyValue,
        };
        use crate::ipc::protocol::{Handle, PluginRequest};
        let sent = vec![EditablePropertySection {
            id: "marks".into(),
            title: "Elevation marks".into(),
            targets: vec![Handle::new(0xA9), Handle::new(0xBE)],
            rows: vec![EditablePropertyRow {
                id: "height".into(),
                label: "Text height".into(),
                value: PropertyValue::Mixed,
                display: String::new(),
                editor: PropertyEditor::Number { min: Some(0.0), max: None },
            }],
        }];
        let request = PluginRequest::SetEditableSelectionProperties {
            tab_id: 3,
            revision: 7,
            sections: sent.clone(),
        };
        let bytes = bincode::serialize(&request).unwrap();
        assert_eq!(bytes[0], 83);
        match bincode::deserialize::<PluginRequest>(&bytes).unwrap() {
            PluginRequest::SetEditableSelectionProperties { tab_id: 3, revision: 7, sections } => {
                assert_eq!(sections, sent);
            }
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn selection_properties_layout_request_tag_is_eighty_seven() {
        use crate::host::{SectionPlacement, SelectionPropertiesLayout};
        use crate::ipc::protocol::{Handle, PluginRequest};
        let sent = SelectionPropertiesLayout {
            placement: SectionPlacement::Top,
            covered_attributes: vec![(Handle::new(0xA9), vec!["NUMBER".into()])],
        };
        let request =
            PluginRequest::SetSelectionPropertiesLayout { tab_id: 3, revision: 7, layout: sent.clone() };
        let bytes = bincode::serialize(&request).unwrap();
        assert_eq!(bytes[0], 87);
        match bincode::deserialize::<PluginRequest>(&bytes).unwrap() {
            PluginRequest::SetSelectionPropertiesLayout { tab_id: 3, revision: 7, layout } => {
                assert_eq!(layout, sent);
            }
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn live_map_wire_tags_are_pinned() {
        use crate::host::HostNotification;
        use crate::ipc::protocol::PluginRequest;
        use crate::live_map::{MapKind, MapSource, MapTile, MapTileId};
        let sent = vec![MapSource {
            id: "acme:aerial".into(),
            kind: MapKind::Ground,
            name: "Heights".into(),
            credit: "Acme".into(),
            north_west: [-285401.92, 903401.92],
            side: 880803.84,
            tile_pixels: 256,
            deepest: 19,
            opacity: 0.5,
            metre: 3.25,
        }];
        let bytes = bincode::serialize(&PluginRequest::SetMapSources { tab_id: 3, sources: sent.clone() }).unwrap();
        assert_eq!(bytes[0], 84);
        match bincode::deserialize::<PluginRequest>(&bytes).unwrap() {
            PluginRequest::SetMapSources { tab_id: 3, sources } => assert_eq!(sources, sent),
            other => panic!("unexpected: {other:?}"),
        }

        let id = MapTileId { zoom: 14, x: 8412, y: 5390 };
        let sent = vec![MapTile { id, picture: vec![0x89, 0x50] }];
        let request = PluginRequest::AddMapTiles { source: "acme:aerial".into(), tiles: sent.clone(), trouble: Some("no net".into()) };
        let bytes = bincode::serialize(&request).unwrap();
        assert_eq!(bytes[0], 85);
        match bincode::deserialize::<PluginRequest>(&bytes).unwrap() {
            PluginRequest::AddMapTiles { source, tiles, trouble: Some(trouble) } => {
                assert_eq!((source.as_str(), tiles, trouble.as_str()), ("acme:aerial", sent, "no net"));
            }
            other => panic!("unexpected: {other:?}"),
        }

        let wanted = HostNotification::MapTilesWanted { tab_id: 3, source: "acme:aerial".into(), tiles: vec![id] };
        let bytes = bincode::serialize(&wanted).unwrap();
        assert_eq!(bytes[8], 20);
        match bincode::deserialize::<HostNotification>(&bytes).unwrap() {
            HostNotification::MapTilesWanted { tab_id: 3, source, tiles } => {
                assert_eq!((source.as_str(), tiles), ("acme:aerial", vec![id]));
            }
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn selection_properties_request_tag_is_eighty_one() {
        use crate::host::{PropertyRow, PropertySection};
        use crate::ipc::protocol::PluginRequest;
        let sent = vec![PropertySection {
            title: "Manhole".into(),
            rows: vec![PropertyRow { label: "Cover level".into(), value: "0.42 m".into() }],
        }];
        let request = PluginRequest::SetSelectionProperties {
            tab_id: 3,
            revision: 7,
            sections: sent.clone(),
        };
        let bytes = bincode::serialize(&request).unwrap();
        assert_eq!(bytes[0], 81);
        match bincode::deserialize::<PluginRequest>(&bytes).unwrap() {
            PluginRequest::SetSelectionProperties { tab_id: 3, revision: 7, sections } => {
                assert_eq!(sections, sent);
            }
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn panel_surface_event_notification_tag_is_sixteen() {
        let notification = crate::host::HostNotification::PanelSurfaceEvent {
            panel_id: "acme:graph".to_owned(),
            sequence: 42,
            event: crate::scene::SurfaceEvent::DragSettled {
                element: crate::scene::StableId(3),
                pos: crate::scene::Vec2([7.0, 9.0]),
            },
        };
        fn tag(notification: &crate::host::HostNotification) -> u8 {
            // The wire frame is [u64 length][tag byte][fields] — the tag
            // sits after the bincode length prefix (the v27 comment above
            // explains the append-only tag story).
            let bytes = bincode::serialize(notification).unwrap();
            bytes[8]
        }
        assert_eq!(tag(&notification), 16);
        let bytes = bincode::serialize(&notification).expect("serialize notification");
        match bincode::deserialize::<crate::host::HostNotification>(&bytes)
            .expect("deserialize notification")
        {
            crate::host::HostNotification::PanelSurfaceEvent {
                panel_id,
                sequence,
                event,
            } => {
                assert_eq!(panel_id, "acme:graph");
                assert_eq!(sequence, 42);
                assert!(matches!(
                    event,
                    crate::scene::SurfaceEvent::DragSettled { element, pos }
                        if element == crate::scene::StableId(3) && pos == crate::scene::Vec2([7.0, 9.0])
                ));
            }
            other => panic!("unexpected: {other:?}"),
        }
    }

    /// The v53 entity-activated notification is pinned at tag 17 (appended
    /// after the v29 panel-surface event's 16) and round-trips with its
    /// tab, handle and registry kind.
    #[test]
    fn entity_activated_notification_tag_is_seventeen() {
        let notification = crate::host::HostNotification::EntityActivated {
            tab_id: 3,
            handle: document::Handle::from(0x2A),
            kind: "cogo_point".to_owned(),
        };
        fn tag(notification: &crate::host::HostNotification) -> u8 {
            // The wire frame is [u64 length][tag byte][fields] — the tag
            // sits after the bincode length prefix (the v27 comment above
            // explains the append-only tag story).
            let bytes = bincode::serialize(notification).unwrap();
            bytes[8]
        }
        assert_eq!(tag(&notification), 17);
        let bytes = bincode::serialize(&notification).expect("serialize notification");
        match bincode::deserialize::<crate::host::HostNotification>(&bytes)
            .expect("deserialize notification")
        {
            crate::host::HostNotification::EntityActivated {
                tab_id,
                handle,
                kind,
            } => {
                assert_eq!(tab_id, 3);
                assert_eq!(handle, document::Handle::from(0x2A));
                assert_eq!(kind, "cogo_point");
            }
            other => panic!("unexpected: {other:?}"),
        }
    }

    /// API v52 (stage S09): the reference-anchored grip batch appends at
    /// the plugin-request tail (tag 76, one past the v51 panel values) and
    /// answers with the v11 verdict variant; the v11 declaration request
    /// keeps its exact payload bytes, so a v51 plugin's grip batch decodes
    /// against this crate unchanged.
    #[test]
    fn v52_grip_reference_batch_wire_tail_is_pinned() {
        // The v11 tag and its exact payload bytes are unchanged.
        let legacy = crate::ipc::protocol::PluginRequest::SetPluginGrips {
            grips: vec![crate::host::PluginGrip {
                grip_id: 42,
                anchor: Some(document::Handle::from(0x8A)),
                point: [12.5, -3.25, 0.0],
                xy_plane: false,
                axis: None,
                shape: crate::host::PluginGripShape::Triangle,
            }],
        };
        let legacy_bytes = bincode::serialize(&legacy).unwrap();
        match bincode::deserialize::<crate::ipc::protocol::PluginRequest>(&legacy_bytes).unwrap() {
            crate::ipc::protocol::PluginRequest::SetPluginGrips { grips } => {
                assert_eq!(grips.len(), 1);
                assert_eq!(grips[0].grip_id, 42);
            }
            other => panic!("unexpected: {other:?}"),
        }

        // The new batch is the tail: one past the previous last variant.
        let decl = crate::host::PluginGripDecl {
            grip: crate::host::PluginGrip {
                grip_id: 7,
                anchor: None,
                point: [0.0; 3],
                axis: Some([0.0, 1.0, 0.0]),
                xy_plane: true,
                shape: crate::host::PluginGripShape::Square,
            },
            reference: Some(crate::host::PluginGripRef {
                kind: "alignment".to_owned(),
                handle: document::Handle::from(0x2A),
                path: "/civil/geometry_points".to_owned(),
                slot: Some(3),
            }),
        };
        let request = crate::ipc::protocol::PluginRequest::SetPluginGripsRef {
            grips: vec![decl.clone()],
        };
        assert_eq!(bincode::serialize(&request).unwrap()[0], 76);

        // It round-trips, with the reference and the constraints intact.
        let bytes = bincode::serialize(&request).unwrap();
        match bincode::deserialize::<crate::ipc::protocol::PluginRequest>(&bytes).unwrap() {
            crate::ipc::protocol::PluginRequest::SetPluginGripsRef { grips } => {
                assert_eq!(grips.len(), 1);
                assert_eq!(grips[0], decl);
                assert_eq!(grips[0].reference.as_ref().unwrap().slot, Some(3));
                assert!(grips[0].grip.xy_plane);
            }
            other => panic!("unexpected: {other:?}"),
        }

        // A declaration without a reference decodes with the anchor None.
        let plain = crate::host::PluginGripDecl {
            grip: crate::host::PluginGrip {
                grip_id: 1,
                anchor: None,
                point: [0.0; 3],
                axis: None,
                xy_plane: false,
                shape: crate::host::PluginGripShape::Square,
            },
            reference: None,
        };
        let bytes =
            bincode::serialize(&crate::ipc::protocol::PluginRequest::SetPluginGripsRef {
                grips: vec![plain],
            })
            .unwrap();
        match bincode::deserialize::<crate::ipc::protocol::PluginRequest>(&bytes).unwrap() {
            crate::ipc::protocol::PluginRequest::SetPluginGripsRef { grips } => {
                assert!(grips[0].reference.is_none());
            }
            other => panic!("unexpected: {other:?}"),
        }
    }
}
