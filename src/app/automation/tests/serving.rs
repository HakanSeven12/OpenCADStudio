//! The socket server and the entity type labels.

/// A JSON-lines client streaming one endless line must not be buffered
/// (or processed) without bound: `BufRead::lines` grows its `String` by
/// doubling until the allocation aborts the process — an abort nobody
/// upstream can catch. The connection is dropped at the cap instead.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn serve_socket_drops_a_client_streaming_an_oversize_line() {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpStream;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU16, Ordering};

    let bound = Arc::new(AtomicU16::new(0));
    let listen_bound = bound.clone();
    std::thread::spawn(move || {
        let mut app = super::super::OpenCADStudio::new_for_test();
        super::super::server::serve_socket(&mut app, 0, &listen_bound);
    });
    let mut port = 0;
    for _ in 0..50 {
        port = bound.load(Ordering::SeqCst);
        if port != 0 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    assert_ne!(port, 0, "listener never bound a port");

    let client = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    client
        .set_read_timeout(Some(std::time::Duration::from_secs(10)))
        .expect("read timeout");
    let mut reader = BufReader::new(client.try_clone().expect("clone"));
    let mut banner = String::new();
    reader.read_line(&mut banner).expect("ready banner");
    assert!(banner.contains("ready"), "{banner}");

    // Stream >64 MiB without a newline from its own thread: the payload
    // dwarfs any socket buffer, so one thread would deadlock writing
    // before the server reads.
    let mut writer = client.try_clone().expect("clone");
    let payload = std::thread::spawn(move || {
        let chunk = vec![b'A'; 1024 * 1024];
        for _ in 0..65 {
            if writer.write_all(&chunk).is_err() {
                return;
            }
        }
        let _ = writer.write_all(b"\n");
        let _ = writer.flush();
    });

    // The server must drop the connection WITHOUT answering: a response
    // means the oversize line was read whole and handed to the dispatcher.
    let mut response = String::new();
    let read = reader.read_line(&mut response);
    assert_eq!(
        read.unwrap_or(0),
        0,
        "oversize line must be dropped, not processed — got: {response:?}"
    );
    payload.join().unwrap();
}

/// A client that connects and says nothing must not hold the automation
/// port forever: `serve_socket` serves one client at a time, so a read
/// that never completes (no timeout was ever set on this path, unlike
/// `rest.rs`, `http_bridge.rs` and `control::transport`) wedges the
/// accept loop and every later client hangs waiting for the `ready`
/// banner. The server drops an idle connection at its timeout and goes
/// back to accepting.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn serve_socket_drops_an_idle_client_and_keeps_serving() {
    use std::io::{BufRead, BufReader};
    use std::net::TcpStream;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU16, Ordering};
    use std::time::Duration;

    let bound = Arc::new(AtomicU16::new(0));
    let listen_bound = bound.clone();
    std::thread::spawn(move || {
        let mut app = super::super::OpenCADStudio::new_for_test();
        super::super::server::serve_socket_with_idle(&mut app, 0, &listen_bound, Duration::from_millis(300));
    });
    let mut port = 0;
    for _ in 0..50 {
        port = bound.load(Ordering::SeqCst);
        if port != 0 {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    assert_ne!(port, 0, "listener never bound a port");

    let first = TcpStream::connect(("127.0.0.1", port)).expect("connect first client");
    first
        .set_read_timeout(Some(Duration::from_secs(5)))
        .expect("read timeout");
    let mut reader = BufReader::new(first.try_clone().expect("clone"));
    let mut banner = String::new();
    reader.read_line(&mut banner).expect("ready banner");
    assert!(banner.contains("ready"), "{banner}");

    // Say nothing: the server must drop the idle connection at its read
    // timeout instead of holding the accept loop hostage.
    let mut tail = String::new();
    let read = reader.read_line(&mut tail).unwrap_or_else(|error| {
        panic!("idle connection must be closed by the server, blocked instead: {error}")
    });
    assert_eq!(read, 0, "idle connection must see EOF, got {tail:?}");

    // And the port must still serve the next client.
    let second = TcpStream::connect(("127.0.0.1", port)).expect("connect second client");
    second
        .set_read_timeout(Some(Duration::from_secs(5)))
        .expect("read timeout");
    let mut reader2 = BufReader::new(second.try_clone().expect("clone"));
    let mut banner2 = String::new();
    reader2
        .read_line(&mut banner2)
        .expect("second ready banner");
    assert!(banner2.contains("ready"), "{banner2}");
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn serve_socket_drops_pre_auth_blank_and_trickle_without_blocking_auth_client() {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpStream;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU16, Ordering};
    use std::time::Duration;

    let bound = Arc::new(AtomicU16::new(0));
    let listen_bound = bound.clone();
    std::thread::spawn(move || {
        let mut app = super::super::OpenCADStudio::new_for_test();
        super::super::server::serve_socket_with_idle(&mut app, 0, &listen_bound, Duration::from_millis(250));
    });
    let mut port = 0;
    for _ in 0..50 {
        port = bound.load(Ordering::SeqCst);
        if port != 0 {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_ne!(port, 0);

    // Peer 1 sends a blank line pre-auth -> must be dropped immediately.
    let mut blank_peer = TcpStream::connect(("127.0.0.1", port)).unwrap();
    let _ = blank_peer.set_read_timeout(Some(Duration::from_secs(2)));
    let mut blank_reader = BufReader::new(blank_peer.try_clone().unwrap());
    let mut banner = String::new();
    blank_reader.read_line(&mut banner).unwrap();
    assert!(banner.contains("ready"), "{banner}");
    blank_peer.write_all(b"\n").unwrap();
    blank_peer.flush().unwrap();
    let mut after_blank = String::new();
    assert_eq!(blank_reader.read_line(&mut after_blank).unwrap_or(0), 0);

    // Peer 2 trickles bytes slowly -> must not block Peer 3 and must time out at ~250ms.
    let mut trickle = TcpStream::connect(("127.0.0.1", port)).unwrap();
    let _ = trickle.set_read_timeout(Some(Duration::from_secs(2)));
    let mut trickle_reader = BufReader::new(trickle.try_clone().unwrap());
    banner.clear();
    trickle_reader.read_line(&mut banner).unwrap();
    let trickle_writer = std::thread::spawn(move || {
        for _ in 0..10 {
            if trickle.write_all(b"{").is_err() || trickle.flush().is_err() {
                return;
            }
            std::thread::sleep(Duration::from_millis(60));
        }
    });

    let mut authed = TcpStream::connect(("127.0.0.1", port)).unwrap();
    let _ = authed.set_read_timeout(Some(Duration::from_secs(2)));
    let mut authed_reader = BufReader::new(authed.try_clone().unwrap());
    banner.clear();
    authed_reader.read_line(&mut banner).unwrap();
    let req = serde_json::json!({"protocol":1,"op":"state","token":crate::rest::api_token()});
    writeln!(authed, "{req}").unwrap();
    authed.flush().unwrap();
    let mut reply = String::new();
    authed_reader.read_line(&mut reply).unwrap();
    let parsed: serde_json::Value = serde_json::from_str(&reply).unwrap();
    assert_eq!(parsed["ok"], true, "{parsed}");

    let mut trickle_tail = String::new();
    assert_eq!(trickle_reader.read_line(&mut trickle_tail).unwrap_or(0), 0);
    let _ = trickle_writer.join();
}

#[test]
fn entity_json_display_type_is_native_without_a_label() {
    let entity = document::EntityType::Point(document::entities::Point::new());
    let json = super::super::entity_json(&document::Document::new(), &entity, "summary", None);
    assert_eq!(json["type"], "Point");
    assert_eq!(json["display_type"], "Point");
}

#[test]
fn entity_json_display_type_qualifies_the_label() {
    let entity = document::EntityType::Point(document::entities::Point::new());
    let json = super::super::entity_json(
        &document::Document::new(),
        &entity,
        "summary",
        Some(crate::plugin::entity_labels::CustomEntityClassLabel {
            label: "Survey Point".to_string(),
            class_only: false,
        }),
    );
    assert_eq!(json["type"], "Point");
    assert_eq!(json["display_type"], "Survey Point (Point)");
}

#[test]
fn query_reports_native_display_type_for_plugin_classed_entities() {
    // End-to-end through the automation query surface: an entity stamped
    // with a plugin class identity keeps the native display while no
    // declaring plugin is loaded (labels activate only through the live
    // plugin manager, which the test harness does not populate).
    let mut app = super::super::OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let mut entity = document::EntityType::Point(document::entities::Point::new());
    let mut record = document::xdata::ExtendedDataRecord::new("CVIFC");
    record.add_value(document::xdata::XDataValue::String(
        "CVIFC-CLASS:POINTMARK".to_string(),
    ));
    entity.common_mut().extended_data.add_record(record);
    app.tabs[i].scene.add_entity(entity);

    let query = app.automation_op(r#"{"op":"query","type":"Point"}"#);
    assert_eq!(query["entities"][0]["type"], "Point");
    assert_eq!(query["entities"][0]["display_type"], "Point");
}
