//! Headless automation server (`OpenCADStudio --serve`).
//!
//! Drives the app without a GUI over a line-based JSON protocol: one request
//! object per line on stdin, one response object per line on stdout. State (the
//! active document) persists across requests, so an external process — a script
//! or an AI agent — can act, observe, and act again.
//!
//! Operations:
//! - `{"op":"new"}`                          — start an empty document
//! - `{"op":"open","path":"file.dwg"}`       — load a drawing
//! - `{"op":"run","cmd":"LAYER SET Walls"}`      — run a command (the same dispatcher
//!                                             the GUI command line uses)
//! - `{"op":"entities"}`                     — summary count by entity type
//! - `{"op":"save","path":"out.dwg"}`        — write the document (path optional
//!                                             once opened/saved)
//! - `{"op":"plugin_wait"}`                  — serve the plugins until they
//!   have asked nothing for `quiet_ms`, or until each of `plugins` said it
//!   is done; send it before `plot`.
//! - `{"op":"civil_station_offset",...}`     — the point at an alignment's
//!                                             station, offset_distance across
//!                                             it (read)
//! - `{"op":"civil_surface_stats",...}`      — a TIN surface's elevation
//!                                             bounds and counts (read)
//! - `{"op":"civil_surface_mesh",...}`       — a TIN surface's visible mesh,
//!                                             vertices and triangle indices
//!                                             (read)
//! - `{"op":"list_objects","class":...}`     — the dictionary family's objects:
//!                                             point groups, grading criteria
//!                                             (sets), grading groups, point
//!                                             styles, label styles (read)
//! - `{"op":"get_object","handle":"…"}`      — one dictionary object's full
//!                                             decoded view (read)

#[cfg(not(target_arch = "wasm32"))]
use crate::io::line_read::{MAX_LINE_BYTES, DeadlineStream, lines_capped, read_line_capped};
use std::collections::{BTreeMap, HashSet};
#[cfg(not(target_arch = "wasm32"))]
use std::io::Write;
use std::path::PathBuf;

use serde_json::{Value, json};
#[cfg(not(target_arch = "wasm32"))]
use iced::Task;
#[cfg(not(target_arch = "wasm32"))]
use sha2::{Digest, Sha256};

use super::Message;
use super::OpenCADStudio;
use super::control::{layout_listing, page_setup_read};
use crate::ui::messages::HistoryMsg;
#[cfg(not(target_arch = "wasm32"))]
use crate::ui::messages::PlatformMsg;

/// Run the headless JSON server. Default transport is stdin/stdout; with
/// `--port <N>` it instead listens on `127.0.0.1:<N>` and serves one client at
/// a time (the document session persists across reconnects); every socket
/// request carries `"token"` (see `rest::api_token`).
#[cfg(not(target_arch = "wasm32"))]
pub fn serve(read_only: bool) {
    let mut app = OpenCADStudio::new_headless(read_only);
    match port_arg() {
        Some(port) => serve_socket(
            &mut app,
            port,
            &std::sync::Arc::new(std::sync::atomic::AtomicU16::new(0)),
        ),
        None => serve_stdio(&mut app),
    }
}

/// Headless one-shot format conversion (`--export IN OUT`). Loads `input`,
/// writes `output` (format chosen from `output`'s extension), and returns a
/// process exit code (0 on success, 3 when MTEXT data, or an object that a DXF
/// or a converter's format cannot hold, would be lost without `allow_lossy`). No window is created.
#[cfg(not(target_arch = "wasm32"))]
pub fn export_headless(
    input: &std::path::Path,
    output: &std::path::Path,
    target_version: Option<&str>,
    allow_lossy: bool,
) -> i32 {
    crate::servers::allow_chosen(input);
    let doc = match crate::io::load_file(input) {
        Ok(doc) => doc,
        Err(e) => {
            eprintln!("export: cannot read {}: {e}", input.display());
            return 1;
        }
    };
    let servers = crate::io::drawing_servers::refused_servers(&doc);
    if !servers.is_empty() {
        eprintln!(
            "export: files on {} were not loaded: the server is not allowed",
            servers.join(", ")
        );
    }
    let version = match target_version {
        Some(value) => match crate::io::parse_target_version(value) {
            Ok(version) => version,
            Err(e) => {
                eprintln!("export: {e}");
                return 2;
            }
        },
        None => doc.version,
    };
    let is_dxf = output
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("dxf"));
    let mut losses: Vec<String> = crate::io::mtext_losses_on_save(&doc, version, is_dxf)
        .into_iter()
        .map(|(loss, count)| loss.message(count))
        .collect();
    if is_dxf {
        losses.extend(crate::io::dropped_on_dxf_save(&doc, version));
    }
    let extension = output.extension().unwrap_or_default().to_string_lossy();
    if let Some(format) = ocs_save::external_format(&extension) {
        let prepared = crate::io::prepare_document_for_save(doc.clone(), version);
        // A write that fails outright is reported by the save itself.
        losses.extend(ocs_save::external_losses(&prepared, format).unwrap_or_default());
    }
    for loss in &losses {
        eprintln!("export: {} would lose {loss}", output.display());
    }
    if !losses.is_empty() && !allow_lossy {
        eprintln!("export: refused; pass --allow-lossy to write it anyway");
        return 3;
    }
    match crate::io::save_copy(&doc, output, version, allow_lossy) {
        Ok(()) => {
            println!("Exported {} → {}", input.display(), output.display());
            0
        }
        Err(e) => {
            eprintln!("export: cannot write {}: {e}", output.display());
            1
        }
    }
}

/// Unattended script run (`--batch SCRIPT`, or `--each SCRIPT FILES...`)
/// with no window; returns the process exit code (2: unreadable script).
#[cfg(not(target_arch = "wasm32"))]
pub fn run_batch(script: &std::path::Path, files: &[PathBuf], read_only: bool) -> i32 {
    match std::fs::read_to_string(script) {
        Ok(text) => OpenCADStudio::new_headless(read_only).run_batch(&text, files),
        Err(e) => {
            eprintln!("batch: cannot read {}: {e}", script.display());
            2
        }
    }
}

/// `--port <N>` if present on the command line.
#[cfg(not(target_arch = "wasm32"))]
fn port_arg() -> Option<u16> {
    let mut args = std::env::args();
    while let Some(a) = args.next() {
        if a == "--port" {
            return args.next().and_then(|s| s.parse().ok());
        }
    }
    None
}

#[cfg(not(target_arch = "wasm32"))]
fn ready() -> Value {
    json!({
        "ok": true,
        "ready": true,
        "version": env!("OCS_APP_VERSION"),
        "session_id": super::control::session_id(),
    })
}

#[cfg(not(target_arch = "wasm32"))]
fn serve_stdio(app: &mut OpenCADStudio) {
    let stdout = std::io::stdout();
    {
        let mut o = stdout.lock();
        let _ = writeln!(o, "{}", ready());
        let _ = o.flush();
    }
    // The lines are read on a thread of their own, so that what plugins ask
    // is served while the next request has not come yet, as in
    // `serve_socket`. One line waits at most.
    let (lines, incoming) = std::sync::mpsc::sync_channel::<String>(1);
    std::thread::spawn(move || {
        for line in lines_capped(std::io::stdin().lock(), MAX_LINE_BYTES) {
            let Ok(line) = line else { break };
            if lines.send(line).is_err() {
                break;
            }
        }
    });
    loop {
        let line = match incoming.recv_timeout(std::time::Duration::from_millis(50)) {
            Ok(line) => line,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                app.pump_plugin_requests();
                continue;
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        };
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let resp = app.automation_op(line);
        let mut o = stdout.lock();
        let _ = writeln!(o, "{resp}");
        let _ = o.flush();
    }
}

/// Idle timeout for one `--serve` socket client — the same 15 s every other
/// transport in the codebase uses (`rest.rs`, `http_bridge.rs`,
/// `control::transport`), and the only one this path was missing.
#[cfg(not(target_arch = "wasm32"))]
const SERVE_IDLE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);

/// Serve one socket client at a time on `127.0.0.1:port`. An idle client is
/// disconnected after [`SERVE_IDLE_TIMEOUT`] — the accept loop is
/// single-threaded, so a read that never completes would wedge the port for
/// every later client. The document session survives reconnects.
#[cfg(not(target_arch = "wasm32"))]
fn serve_socket(
    app: &mut OpenCADStudio,
    port: u16,
    bound_port: &std::sync::Arc<std::sync::atomic::AtomicU16>,
) {
    serve_socket_with_idle(app, port, bound_port, SERVE_IDLE_TIMEOUT)
}

/// [`serve_socket`] with an explicit per-client idle timeout (a test seam;
/// production traffic uses [`SERVE_IDLE_TIMEOUT`]).
#[cfg(not(target_arch = "wasm32"))]
fn serve_socket_with_idle(
    app: &mut OpenCADStudio,
    port: u16,
    bound_port: &std::sync::Arc<std::sync::atomic::AtomicU16>,
    idle: std::time::Duration,
) {
    const SERVE_MAX_CONNECTIONS: usize = 8;

    struct ServeJob {
        request: String,
        reply: std::sync::mpsc::Sender<Value>,
    }

    let listener = match std::net::TcpListener::bind(("127.0.0.1", port)) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("--serve: cannot bind 127.0.0.1:{port}: {e}");
            return;
        }
    };
    let bound = listener.local_addr().map(|a| a.port()).unwrap_or(port);
    bound_port.store(bound, std::sync::atomic::Ordering::SeqCst);
    eprintln!("OpenCADStudio --serve listening on 127.0.0.1:{bound}");
    crate::rest::announce_token();
    let workers = match crate::io::connection_workers::ConnectionWorkers::new(
        "ocs-serve",
        SERVE_MAX_CONNECTIONS,
    ) {
        Ok(workers) => workers,
        Err(error) => {
            eprintln!("--serve: cannot start connection workers: {error}");
            return;
        }
    };
    let (jobs, incoming) = std::sync::mpsc::channel::<ServeJob>();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let jobs = jobs.clone();
            workers.try_execute(move || {
                let _ = stream.set_write_timeout(Some(idle));
                let Ok(read_half) = stream.try_clone() else {
                    return;
                };
                let mut writer = stream;
                if writeln!(writer, "{}", ready()).is_err() || writer.flush().is_err() {
                    return;
                }
                let mut reader = std::io::BufReader::new(DeadlineStream::new(
                    read_half,
                    std::time::Instant::now() + idle,
                ));
                let mut authenticated = false;
                let mut line = String::new();
                loop {
                    match read_line_capped(&mut reader, &mut line, MAX_LINE_BYTES) {
                        Ok(0) | Err(_) => break,
                        Ok(_) => {}
                    }
                    let trimmed = line.trim();
                    if trimmed.is_empty() {
                        if !authenticated {
                            break;
                        }
                        continue;
                    }
                    // Loopback is shared by every process and user on the machine:
                    // each request carries the session token, like the GUI's own
                    // channel, and a connection that fails it is dropped.
                    let mut request: Value = serde_json::from_str(trimmed).unwrap_or(Value::Null);
                    if !crate::rest::token_matches(request["token"].as_str()) {
                        let _ = writeln!(writer, "{}", crate::rest::unauthorized());
                        let _ = writer.flush();
                        break;
                    }
                    authenticated = true;
                    if let Some(object) = request.as_object_mut() {
                        object.remove("token");
                    }
                    let (reply_tx, reply_rx) = std::sync::mpsc::channel();
                    if jobs
                        .send(ServeJob {
                            request: request.to_string(),
                            reply: reply_tx,
                        })
                        .is_err()
                    {
                        break;
                    }
                    let Ok(resp) = reply_rx.recv() else {
                        break;
                    };
                    if writeln!(writer, "{resp}").is_err() || writer.flush().is_err() {
                        break;
                    }
                    reader
                        .get_mut()
                        .set_deadline(std::time::Instant::now() + idle);
                }
            });
        }
    });

    loop {
        match incoming.recv_timeout(std::time::Duration::from_millis(50)) {
            Ok(job) => {
                let resp = app.automation_op(&job.request);
                let _ = job.reply.send(resp);
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => app.pump_plugin_requests(),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
}

/// The entities inside block definitions: owned by (or listed in) a block
/// record that is not a layout's model or paper space.
pub(in crate::app) fn definition_members(
    document: &document::Document,
) -> std::collections::HashSet<document::Handle> {
    let mut layouts: std::collections::HashSet<document::Handle> = document
        .objects
        .values()
        .filter_map(|object| match object {
            document::objects::ObjectType::Layout(layout) if !layout.block_record.is_null() => {
                Some(layout.block_record)
            }
            _ => None,
        })
        .collect();
    layouts.extend(document.block_records.iter().filter_map(|record| {
        let name = record.name.to_ascii_uppercase();
        (name.starts_with("*MODEL_SPACE") || name.starts_with("*PAPER_SPACE"))
            .then_some(record.handle)
    }));
    let definitions: std::collections::HashSet<document::Handle> = document
        .block_records
        .iter()
        .filter(|record| !layouts.contains(&record.handle))
        .map(|record| record.handle)
        .collect();
    let mut members: std::collections::HashSet<document::Handle> = document
        .block_records
        .iter()
        .filter(|record| definitions.contains(&record.handle))
        .flat_map(|record| record.entity_handles.iter().copied())
        .collect();
    members.extend(
        document
            .entities()
            .filter(|e| definitions.contains(&e.common().owner_handle))
            .map(|e| e.common().handle),
    );
    members
}

/// The entity's curve in plan. A sloping LINE counts by its plan view (#6402);
/// an upright one has none.
fn plan_curve(entity: &document::EntityType) -> Option<ocs_geom::geom2d::Curve> {
    crate::entities::curve::entity_curve_xy(entity).or_else(|| {
        let document::EntityType::Line(line) = entity else {
            return None;
        };
        let mut plan = line.clone();
        plan.start.z = 0.0;
        plan.end.z = 0.0;
        crate::entities::curve::entity_curve_xy(&document::EntityType::Line(plan))
    })
}

/// The height of a LINE where its plan view passes `point`: two lines that
/// cross in plan may lie one above the other.
fn line_height_at(entity: &document::EntityType, point: [f64; 2]) -> Option<f64> {
    let document::EntityType::Line(line) = entity else {
        return None;
    };
    let along = line.end - line.start;
    let length_squared = along.x * along.x + along.y * along.y;
    let share = ((point[0] - line.start.x) * along.x + (point[1] - line.start.y) * along.y) / length_squared;
    share.is_finite().then(|| line.start.z + share * along.z)
}

fn err(msg: impl std::fmt::Display) -> Value {
    json!({ "ok": false, "error": msg.to_string() })
}

/// Request ids of the bridge's declared-command runs (API v47, S07):
/// unique per host process, so a plugin can tell two runs apart.
#[cfg(not(target_arch = "wasm32"))]
static BRIDGE_COMMAND_REQUEST: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(1);

#[cfg(not(target_arch = "wasm32"))]
fn next_bridge_command_request_id() -> u64 {
    BRIDGE_COMMAND_REQUEST.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// One typed table cell, as the automation facade's `plugin_panels` read
/// exposes it (api v29, S08): the scalar itself, typed by JSON kind.
fn cell_value_json(value: &ocs_plugin_api::tables::CellValue) -> Value {
    match value {
        ocs_plugin_api::tables::CellValue::Text(text) => json!(text),
        ocs_plugin_api::tables::CellValue::Number(number) => json!(number),
        ocs_plugin_api::tables::CellValue::Bool(flag) => json!(flag),
    }
}

/// The constraints that reference `entity`, as the entity read exposes them:
/// the kind, every distinct participating handle, and whether the solver is
/// still honouring it. Built from the live constraint sets — the structure a
/// document's `ASSOC2DCONSTRAINTGROUP` members decode to on load — so the read
/// names the same constraints the solver enforces.
pub(crate) fn constraint_records_json(
    scene: &crate::scene::Scene,
    entity: document::Handle,
) -> Value {
    let mut records = Vec::new();
    for set in &scene.session.parametric_constraints {
        for constraint in set.constraints_referencing(entity) {
            let mut participants: Vec<String> = Vec::new();
            for reference in &constraint.refs {
                let handle = format!("{:X}", reference.entity.value());
                if !participants.contains(&handle) {
                    participants.push(handle);
                }
            }
            let conflict = set
                .conflicts
                .iter()
                .find(|(id, _)| *id == constraint.id)
                .map(|(_, kind)| match kind {
                    ocs_constraints::diagnosis::RedundancyKind::Redundant => "Redundant",
                    ocs_constraints::diagnosis::RedundancyKind::Conflicting => "Conflicting",
                });
            // A dimensional constraint's form lives on the dimension it
            // draws; a geometric constraint has none.
            let form = set
                .dimensions
                .get(&constraint.id)
                .and_then(|dimension| scene.dimension_form(*dimension));
            records.push(json!({
                "kind": constraint.kind.label(),
                "participants": participants,
                "enabled": constraint.enabled,
                "conflict": conflict,
                "form": form,
            }));
        }
    }
    Value::Array(records)
}

fn v3(v: document::types::Vector3) -> Value {
    json!([v.x, v.y, v.z])
}

pub(crate) fn entity_type_matches(entity: &document::EntityType, requested: &str) -> bool {
    if crate::entities::names::ui_name(entity).eq_ignore_ascii_case(requested) {
        return true;
    }
    // Every civil object still answers to the generic name too.
    if matches!(entity, document::EntityType::Extended(_))
        && requested.eq_ignore_ascii_case("Extended Entity")
    {
        return true;
    }
    let record_name = crate::entities::names::dxf_name(entity);
    if record_name != "ENTITY" && record_name.eq_ignore_ascii_case(requested) {
        return true;
    }
    // A civil / AEC Extended entity's identity is its class record's dxf_name
    // ("AECC_ALIGNMENT", "AECC_COGO_POINT"), which `dxf_name()` hides behind
    // the "ENTITY" blacklisted above. Compare the class name too, so scripts
    // can query these by class instead of only via `where /data/<Toolset>/...`.
    if let document::EntityType::Extended(extended) = entity {
        if extended.class_name().eq_ignore_ascii_case(requested) {
            return true;
        }
    }
    // The node library's object names ("Construction Line", "2D Solid").
    use crate::ui::node_graph::{OBJECTS, ObjectKind};
    OBJECTS.iter().any(|kind| {
        *kind != ObjectKind::Object
            && kind.name().eq_ignore_ascii_case(requested)
            && kind.matches(entity)
    })
}

/// One entity as JSON. Summary mode carries identity only, geometry adds the
/// entity's defining values, and full also includes its world bounds, measured
/// through a block definition so a reference reports what it draws rather than
/// where it was placed.
///
/// `custom_label` is the plugin-declared class façade for the entity's XDATA
/// identity, if a live declaring plugin provides one; it surfaces as
/// `display_type`, while `type` stays the raw native name so existing scripts
/// and filters keep working.
pub(crate) fn entity_json(
    document: &document::Document,
    e: &document::EntityType,
    detail: &str,
    custom_label: Option<crate::plugin::entity_labels::CustomEntityClassLabel>,
) -> Value {
    use document::EntityType as E;
    let c = e.common();
    let mut obj = json!({
        "handle": format!("{:X}", c.handle.value()),
        "type": crate::entities::names::ui_name(e),
        "display_type": crate::plugin::entity_labels::display_type_title(
            custom_label,
            crate::entities::names::ui_name(e).to_string(),
        ),
        "layer": c.layer,
        // The record that draws the entity: a layout's block record for
        // drawing geometry, a definition's for its children.
        "owner": format!("{:X}", c.owner_handle.value()),
    });
    if detail == "summary" {
        return obj;
    }
    let map = obj.as_object_mut().expect("json object");
    match e {
        E::Line(l) => {
            map.insert("start".into(), v3(l.start));
            map.insert("end".into(), v3(l.end));
        }
        E::Circle(cc) => {
            map.insert("center".into(), v3(cc.center));
            map.insert("radius".into(), json!(cc.radius));
        }
        E::Arc(a) => {
            map.insert("center".into(), v3(a.center));
            map.insert("radius".into(), json!(a.radius));
            map.insert("start_angle".into(), json!(a.start_angle));
            map.insert("end_angle".into(), json!(a.end_angle));
        }
        E::Spline(spline) => {
            map.insert("degree".into(), json!(spline.degree));
            map.insert("knots".into(), json!(spline.knots));
            map.insert(
                "control_points".into(),
                json!(
                    spline
                        .control_points
                        .iter()
                        .map(|point| v3(*point))
                        .collect::<Vec<_>>()
                ),
            );
            map.insert(
                "fit_points".into(),
                json!(
                    spline
                        .fit_points
                        .iter()
                        .map(|point| v3(*point))
                        .collect::<Vec<_>>()
                ),
            );
            map.insert("weights".into(), json!(spline.weights));
        }
        E::Point(p) => {
            map.insert("location".into(), v3(p.location));
        }
        E::Ellipse(el) => {
            map.insert("center".into(), v3(el.center));
            map.insert("major_axis".into(), v3(el.major_axis));
        }
        E::Text(t) => {
            map.insert("value".into(), json!(t.value));
            map.insert(
                "text".into(),
                json!(crate::entities::text_support::resolve_dxf_special_chars(
                    &t.value
                )),
            );
            map.insert("position".into(), v3(t.insertion_point));
            map.insert("height".into(), json!(t.height));
        }
        E::MText(t) => {
            map.insert("value".into(), json!(t.value));
            map.insert(
                "text".into(),
                json!(
                    document::entities::mtext_format::parse_mtext(&t.value, true).to_plain_text()
                ),
            );
            map.insert("position".into(), v3(t.insertion_point));
            map.insert("height".into(), json!(t.height));
        }
        E::LwPolyline(pl) => {
            let pts: Vec<Value> = pl
                .vertices
                .iter()
                .map(|v| json!([v.location.x, v.location.y]))
                .collect();
            map.insert("vertices".into(), json!(pts));
        }
        E::Insert(ins) => {
            map.insert("block".into(), json!(ins.block_name));
            map.insert("position".into(), v3(ins.insert_point));
            map.insert("scale".into(), json!([ins.x_scale(), ins.y_scale(), ins.z_scale()]));
            map.insert("rotation_deg".into(), json!(ins.rotation.to_degrees()));
            let attributes: serde_json::Map<String, Value> = ins
                .attributes
                .iter()
                .map(|attribute| (attribute.tag.clone(), json!(attribute.value)))
                .collect();
            map.insert("attributes".into(), Value::Object(attributes));
            // An attribute reference carries its own baked position, its own
            // rotation with the insert's already composed in, and a height the
            // insert's scale has reached, so the read reports each child as it
            // stands rather than collapsing the list to a tag and a value.
            // `children` is taken: it names a definition's member entities.
            let children: Vec<Value> = ins
                .attributes
                .iter()
                .map(|attribute| {
                    json!({
                        "tag": attribute.tag,
                        "value": attribute.value,
                        "position": v3(attribute.insertion_point),
                        "rotation": attribute.rotation,
                        "height": attribute.height,
                        "normal": v3(attribute.normal),
                    })
                })
                .collect();
            map.insert("attribute_children".into(), Value::Array(children));
        }
        E::MultiLeader(multileader) => {
            let leaders: Vec<Value> = multileader
                .context
                .leader_roots
                .iter()
                .flat_map(|root| {
                    root.lines.iter().map(move |line| {
                        json!({
                            "index": line.index,
                            "root": root.leader_index,
                            "points": line.points.iter().map(|point| v3(*point)).collect::<Vec<_>>(),
                        })
                    })
                })
                .collect();
            map.insert("leader_count".into(), json!(leaders.len()));
            map.insert("leaders".into(), json!(leaders));
        }
        E::Dimension(dimension) => {
            map.insert("measurement".into(), json!(dimension.measurement()));
            map.insert("style".into(), json!(dimension.base().style_name));
            // A text override replaces the measured value in the display;
            // reporting it lets a caller tell an edited dimension from a
            // plain one without reading the entity record.
            let text = &dimension.base().text;
            if !text.is_empty() {
                map.insert(
                    "text".into(),
                    json!(crate::entities::text_support::resolve_dxf_special_chars(
                        text
                    )),
                );
            }
        }
        // A civil object names its class; a COGO point gives its number,
        // name, description and location (it has no geometry record of its
        // own to read them from).
        E::Extended(x) => {
            if let Some((_, a)) = x.data.toolset_record() {
                map.insert("class".into(), json!(a.dxf_name));
                let number = (a.dxf_name == "AECC_COGO_POINT")
                    .then(|| a.cogo_point_number())
                    .flatten();
                if let Some(n) = number {
                    map.insert("number".into(), json!(n));
                    let points = document::classes::aec::civil::cogo_points(document);
                    if let Some(p) = points.into_iter().find(|p| p.number == n) {
                        map.insert("name".into(), json!(p.name));
                        map.insert("description".into(), json!(p.description));
                        // A point without an elevation reports none.
                        let z = (p.position.z > document::classes::aec::civil::NO_ELEVATION * 0.5).then_some(p.position.z);
                        map.insert("position".into(), json!([p.position.x, p.position.y, z]));
                    }
                }
            }
        }
        _ => {}
    }
    if matches!(e, E::Hatch(_)) {
        // Flattened first-loop boundary (world XY) so clients do not have to
        // dig through the serialized path/edge structures.
        if let E::Hatch(hatch) = e {
            if let Some(path) = hatch.paths.first() {
                let loops: Vec<Value> = path
                    .edges
                    .iter()
                    .filter_map(|edge| match edge {
                        document::entities::BoundaryEdge::Polyline(polyline) => Some(json!(
                            polyline
                                .vertices
                                .iter()
                                .map(|v| [v.x, v.y])
                                .collect::<Vec<_>>()
                        )),
                        _ => None,
                    })
                    .collect();
                if !loops.is_empty() {
                    map.insert("boundary".into(), json!(loops));
                }
            }
        }
    }
    if detail == "full" {
        let (mut min, mut max) = crate::scene::convert::tess::entity_bounds_in(document, e);
        // Text bounds come from the shaped glyphs, and some paths leave the
        // width degenerate (a vertical segment at the insertion point).
        // Widen with the same heuristic the clients fall back to, so
        // region filters on `bounds` stay usable; the raw tess bounds
        // elsewhere (quadtree, hit-testing) are untouched.
        if matches!(e, E::Text(_) | E::MText(_)) && max[0] <= min[0] {
            let (content, height, x) = match e {
                E::Text(t) => (t.value.as_str(), t.height, t.insertion_point.x),
                E::MText(t) => (t.value.as_str(), t.height, t.insertion_point.x),
                _ => unreachable!("matched above"),
            };
            let width = (height.abs() * 0.8 * content.chars().count() as f64).max(1.0);
            min[0] = x;
            max[0] = x + width;
        }
        map.insert("bounds".into(), json!({ "min": min, "max": max }));
        if let Ok(Value::Object(wrapper)) = serde_json::to_value(e) {
            if let Some((_, properties)) = wrapper.into_iter().next() {
                map.insert("properties".into(), properties);
            }
        }
    }
    obj
}

fn request_point(req: &Value, key: &str) -> Option<[f64; 2]> {
    let values = req[key].as_array()?;
    if !(2..=3).contains(&values.len()) {
        return None;
    }
    let x = values[0].as_f64()?;
    let y = values[1].as_f64()?;
    (x.is_finite() && y.is_finite()).then_some([x, y])
}

pub(super) fn request_handle(value: &Value) -> Option<document::Handle> {
    value
        .as_str()
        .and_then(|value| {
            let value = value
                .strip_prefix("0x")
                .or_else(|| value.strip_prefix("0X"))
                .unwrap_or(value);
            u64::from_str_radix(value, 16).ok()
        })
        .map(document::Handle::new)
}

fn projected_fields(mut entity: Value, fields: Option<&Vec<Value>>) -> Value {
    let Some(fields) = fields else { return entity };
    let Some(source) = entity.as_object_mut() else {
        return entity;
    };
    let keep: std::collections::HashSet<&str> = fields.iter().filter_map(Value::as_str).collect();
    source.retain(|key, _| key == "handle" || keep.contains(key.as_str()));
    entity
}

/// An entity a query matched. Its record is built for the page only.
struct Matched<'a> {
    entity: &'a document::EntityType,
    /// Built already when a `where` filter had to read it.
    record: Option<Value>,
    nearest: Option<ocs_geom::geom2d::Closest>,
}

/// What a save to one target would lose: unsupported passthrough records and
/// MTEXT data the DWG/DXF writer cannot store there. Either needs `allow_lossy`.
pub(super) struct SaveLosses {
    pub dropped: usize,
    pub records: Vec<crate::io::DroppedRecord>,
    pub mtext: Vec<(crate::io::MTextTargetLoss, usize)>,
}

impl SaveLosses {
    pub fn of(doc: &document::Document, version: document::DxfVersion, is_dxf: bool) -> Self {
        let records = crate::io::dropped_on_save(doc, version, is_dxf);
        Self {
            dropped: records.len(),
            records,
            mtext: crate::io::mtext_losses_on_save(doc, version, is_dxf),
        }
    }

    pub fn lossless(&self) -> bool {
        self.dropped == 0 && self.mtext.is_empty()
    }

    /// `[{"feature":"columns","objects":1}, …]` for the reply.
    pub fn mtext_json(&self) -> Value {
        self.mtext
            .iter()
            .map(|(loss, objects)| json!({"feature": loss.key(), "objects": objects}))
            .collect()
    }

    /// `[{"type":"SAMPLE_CONFIG","handle":"2A"}, …]` for the reply.
    pub fn records_json(&self) -> Value {
        self.records
            .iter()
            .map(|record| {
                json!({"type": record.kind, "handle": format!("{:X}", record.handle.value())})
            })
            .collect()
    }

    /// The records by type and handle, the first ten of them.
    fn records_text(&self) -> String {
        let mut names: Vec<String> = self.records.iter().take(10).map(ToString::to_string).collect();
        if self.records.len() > names.len() {
            names.push("...".to_owned());
        }
        names.join(", ")
    }

    /// The refusal text without `allow_lossy`, starting lowercase; the
    /// record-only wording is unchanged for drawings without MTEXT losses.
    pub fn refusal(&self) -> String {
        let mut parts = Vec::new();
        if self.dropped > 0 {
            parts.push(format!("{} unsupported record(s) ({})", self.dropped, self.records_text()));
        }
        if !self.mtext.is_empty() {
            let features: Vec<_> = self
                .mtext
                .iter()
                .map(|(loss, objects)| format!("{} on {objects} MTEXT object(s)", loss.key()))
                .collect();
            parts.push(format!("MTEXT data ({})", features.join(", ")));
        }
        format!(
            "conversion would drop {}; set allow_lossy=true to acknowledge",
            parts.join(" and ")
        )
    }
}

pub(super) fn requested_save_target(
    req: &Value,
    default_version: document::DxfVersion,
    default_is_dxf: bool,
    path: Option<&std::path::Path>,
) -> Result<(document::DxfVersion, bool), String> {
    let version = match req["target_version"].as_str() {
        Some(value) => crate::io::parse_target_version(value)?,
        None => default_version,
    };
    let path_format = path
        .and_then(std::path::Path::extension)
        .and_then(|value| value.to_str())
        .map(str::to_ascii_lowercase)
        .filter(|value| value == "dxf" || value == "dwg");
    let requested_format = match req["target_format"].as_str() {
        Some(value) if value.eq_ignore_ascii_case("dxf") => Some("dxf".to_string()),
        Some(value) if value.eq_ignore_ascii_case("dwg") => Some("dwg".to_string()),
        Some(value) => {
            return Err(format!(
                "unsupported target format {value:?}; use dwg or dxf"
            ));
        }
        None => None,
    };
    if let (Some(requested), Some(extension)) = (&requested_format, &path_format) {
        if requested != extension {
            return Err(format!(
                "target_format {requested:?} conflicts with output extension .{extension}"
            ));
        }
    }
    let is_dxf = requested_format
        .or(path_format)
        .map_or(default_is_dxf, |value| value == "dxf");
    Ok((version, is_dxf))
}

fn is_generated_dimension_block_name(name: &str) -> bool {
    let Some(suffix) = name.strip_prefix("*D").or_else(|| name.strip_prefix("*d")) else {
        return false;
    };
    !suffix.is_empty() && suffix.bytes().all(|byte| byte.is_ascii_digit())
}

/// Save-time baking materializes a Dimension's graphics in an anonymous
/// `*D<n>` block. Those members are derived display geometry, not additional
/// logical drawing entities; named block members remain part of the manifest.
fn is_dimension_display_entity(
    document: &document::Document,
    entity: &document::EntityType,
) -> bool {
    let owner = entity.common().owner_handle;
    document
        .block_records
        .iter()
        .any(|block| block.handle == owner && is_generated_dimension_block_name(&block.name))
}

fn document_manifest(document: &document::Document) -> Value {
    let mut by_type: BTreeMap<String, u64> = BTreeMap::new();
    let mut by_layer: BTreeMap<String, u64> = BTreeMap::new();
    let mut total = 0u64;
    for entity in document.entities() {
        if is_dimension_display_entity(document, entity) {
            continue;
        }
        *by_type
            .entry(crate::entities::names::ui_name(entity).to_string())
            .or_default() += 1;
        *by_layer.entry(entity.common().layer.clone()).or_default() += 1;
        total += 1;
    }
    json!({"total":total,"by_type":by_type,"by_layer":by_layer})
}

#[cfg(not(target_arch = "wasm32"))]
fn sha256_file(path: &std::path::Path) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
    let digest = Sha256::digest(bytes);
    Ok(crate::io::recovery::hex_digest(digest))
}

#[cfg(not(target_arch = "wasm32"))]
fn audit_ascii_dxf_references(path: &std::path::Path) -> Result<Value, String> {
    let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
    if bytes.starts_with(b"AutoCAD Binary DXF") {
        return Ok(json!({
            "ok":true,
            "skipped":"binary_dxf",
            "reason":"raw group-code handle audit applies only to ASCII DXF"
        }));
    }
    let text = String::from_utf8_lossy(&bytes).replace("\r\n", "\n");
    let lines: Vec<&str> = text.lines().collect();
    if !lines.len().is_multiple_of(2) {
        return Ok(
            json!({"ok":false,"malformed_pairs":true,"duplicate_handles":[],"dangling_handles":[]}),
        );
    }
    let mut declared = HashSet::from(["0".to_string()]);
    let mut duplicate = std::collections::BTreeSet::new();
    let mut references = Vec::new();
    let mut pairs = Vec::new();
    let mut version = None;
    let mut variable = None;
    // Only a record's first 5/105 is its own handle; SORTENTSTABLE stores its
    // sort handles under 5 as well (#2211).
    let mut record_has_handle = false;
    // A reactor only notifies its target; one left pointing at an erased
    // object (common in drawings from other CAD) is an AUDIT warning there,
    // not a broken file, so it is reported apart and does not fail the save.
    let mut in_reactors = false;
    let mut reactors = Vec::new();
    for pair in lines.chunks_exact(2) {
        let Ok(code) = pair[0].trim().parse::<i32>() else {
            return Ok(
                json!({"ok":false,"malformed_pairs":true,"duplicate_handles":[],"dangling_handles":[]}),
            );
        };
        let value = pair[1].trim().to_ascii_uppercase();
        pairs.push((code, value.clone()));
        if code == 9 {
            variable = Some(value.clone());
        } else if code == 1 && variable.as_deref() == Some("$ACADVER") {
            version = Some(value.clone());
            variable = None;
        }
        if code == 102 {
            in_reactors = value == "{ACAD_REACTORS";
        }
        if code == 0 {
            record_has_handle = false;
            in_reactors = false;
        } else if code == 330 && in_reactors {
            reactors.push(value);
        } else if code == 5 || code == 105 {
            if !std::mem::replace(&mut record_has_handle, true) && !declared.insert(value.clone()) {
                duplicate.insert(value.clone());
            }
        } else if [330, 340, 350, 360, 390].contains(&code) {
            references.push(value);
        }
    }
    let dangling: std::collections::BTreeSet<String> = references
        .into_iter()
        .filter(|handle| !declared.contains(handle))
        .collect();
    let dangling_reactors: std::collections::BTreeSet<String> = reactors
        .into_iter()
        .filter(|handle| !declared.contains(handle))
        .collect();
    let mut in_objects = false;
    let mut pending_section = false;
    let mut records: Vec<(String, Vec<(i32, String)>)> = Vec::new();
    let mut current: Option<(String, Vec<(i32, String)>)> = None;
    for (code, value) in &pairs {
        if *code == 0 && value == "SECTION" {
            pending_section = true;
            continue;
        }
        if pending_section && *code == 2 {
            in_objects = value == "OBJECTS";
            pending_section = false;
            continue;
        }
        if *code == 0 && value == "ENDSEC" {
            if let Some(record) = current.take() {
                records.push(record);
            }
            in_objects = false;
            continue;
        }
        if !in_objects {
            continue;
        }
        if *code == 0 {
            if let Some(record) = current.take() {
                records.push(record);
            }
            current = Some((value.clone(), Vec::new()));
        } else if let Some((_, fields)) = &mut current {
            fields.push((*code, value.clone()));
        }
    }
    let root = records.iter().find_map(|(kind, fields)| {
        let handle = fields
            .iter()
            .find(|(code, _)| *code == 5 || *code == 105)?
            .1
            .clone();
        let owner = fields
            .iter()
            .rev()
            .find(|(code, _)| *code == 330)?
            .1
            .as_str();
        (kind == "DICTIONARY" && owner == "0").then_some(handle)
    });
    let mut orphaned_objects = std::collections::BTreeSet::new();
    if let Some(root_handle) = root {
        let root_targets: HashSet<String> = records
            .iter()
            .find(|(_, fields)| {
                fields
                    .iter()
                    .any(|(code, value)| (*code == 5 || *code == 105) && value == &root_handle)
            })
            .map(|(_, fields)| {
                fields
                    .iter()
                    .filter(|(code, _)| *code == 350 || *code == 360)
                    .map(|(_, value)| value.clone())
                    .collect()
            })
            .unwrap_or_default();
        for (_, fields) in &records {
            let Some(handle) = fields
                .iter()
                .find(|(code, _)| *code == 5 || *code == 105)
                .map(|(_, value)| value)
            else {
                continue;
            };
            let owner = fields
                .iter()
                .rev()
                .find(|(code, _)| *code == 330)
                .map(|(_, value)| value.as_str());
            if owner == Some(root_handle.as_str())
                && handle != &root_handle
                && !root_targets.contains(handle)
            {
                orphaned_objects.insert(handle.clone());
            }
        }
    }
    Ok(json!({
        "ok":duplicate.is_empty() && dangling.is_empty() && orphaned_objects.is_empty(),
        "malformed_pairs":false,
        "declared_handles":declared.len() - 1,
        "duplicate_handles":duplicate,
        "dangling_handles":dangling,
        "dangling_reactors":dangling_reactors,
        "orphaned_objects":orphaned_objects,
        "declared_version":version,
    }))
}

impl OpenCADStudio {
    /// A headless session. `read_only` is the `--read-only` launch flag,
    /// which the GUI takes from its startup config instead. (#1928)
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn new_headless(read_only: bool) -> Self {
        let mut app = Self::new();
        app.lifecycle.read_only = read_only;
        app.lifecycle.headless = true;
        crate::sys::disable_file_dialogs();
        app.control.enabled = true;
        app
    }

    /// The refusal every automation write of the drawing gives in a
    /// `--read-only` session, matching the GUI's SAVE / SAVEAS / SAVEALL.
    pub(super) fn read_only_save_refusal(&self) -> Option<Value> {
        self.lifecycle.read_only.then(|| {
            json!({
                "ok": false,
                "status": "failed",
                "code": "read_only",
                "error": "Read-only session (--read-only): saving is disabled.",
            })
        })
    }

    /// Serve what plugins posted from their worker threads since the last
    /// request; the window's timer does this in the GUI.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn pump_plugin_requests(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = self.update(super::Message::Platform(PlatformMsg::DrainPluginRequests));
        }
    }

    /// `{"op":"plugin_wait","quiet_ms":250,"timeout_ms":5000}`: serve the
    /// plugins until none has asked anything for `quiet_ms`, so what they
    /// draw for the drawing as it is now is there for a `plot` that follows.
    /// `settled` is false when they were still asking at the end.
    ///
    /// A plugin that works longer than `quiet_ms` without a request counts as
    /// done. With `"plugins":[id,…]` it waits for the word of each of them
    /// (`drawing.drawn@1`) on the last change they were told of instead, and
    /// `waiting` names those that have not given it (#5940).
    #[cfg(not(target_arch = "wasm32"))]
    fn plugin_wait(&mut self, req: &Value) -> Value {
        use ocs_plugin_api::process::{background_work_count, wait_background_work};
        use std::time::{Duration, Instant};
        let millis = |name: &str, default: u64, most: u64| match &req[name] {
            Value::Null => Ok(Duration::from_millis(default)),
            value => value
                .as_u64()
                .filter(|ms| *ms <= most)
                .map(Duration::from_millis)
                .ok_or_else(|| err(format!("plugin_wait: \"{name}\" is a whole number from 0 to {most}"))),
        };
        let (quiet, timeout) = match (millis("quiet_ms", 250, 5_000), millis("timeout_ms", 5_000, 60_000)) {
            (Ok(quiet), Ok(timeout)) => (quiet, timeout),
            (Err(error), _) | (_, Err(error)) => return error,
        };
        let named: Option<Vec<String>> = match &req["plugins"] {
            Value::Null => None,
            value => match serde_json::from_value(value.clone()) {
                Ok(named) => Some(named),
                Err(_) => return err("plugin_wait: \"plugins\" is a list of plugin ids".to_owned()),
            },
        };
        if named.is_some() {
            self.notify_plugins_document_changed();
        }
        let tab = &self.tabs[self.active_tab];
        let version = self
            .plugin_ui
            .last_plugin_document
            .filter(|(id, _)| *id == tab.id)
            .map_or_else(|| tab.scene.epochs.document_epoch(), |(_, version)| version);
        let waiting = |app: &Self| -> Vec<String> {
            let drawn = &app.tabs[app.active_tab].plugins_drawn;
            let done = |id: &String| drawn.get(id).is_some_and(|said| *said >= version);
            named.iter().flatten().filter(|id| !done(id)).cloned().collect()
        };
        let start = Instant::now();
        let (mut seen, mut last) = (background_work_count(), start);
        let settled = loop {
            self.pump_plugin_requests();
            let left = if named.is_none() {
                quiet.saturating_sub(last.elapsed())
            } else if waiting(self).is_empty() {
                Duration::ZERO
            } else {
                timeout
            };
            if left.is_zero() {
                break true;
            }
            let Some(rest) = timeout.checked_sub(start.elapsed()).filter(|t| !t.is_zero()) else {
                break false;
            };
            wait_background_work(seen, left.min(rest));
            let count = background_work_count();
            if count != seen {
                (seen, last) = (count, Instant::now());
            }
        };
        let mut answer =
            json!({"ok": true, "settled": settled, "waited_ms": start.elapsed().as_millis() as u64});
        if named.is_some() {
            answer["version"] = json!(version);
            answer["waiting"] = json!(waiting(self));
        }
        answer
    }

    /// Handle one JSON request line and return the JSON response.
    #[cfg(any(test, not(target_arch = "wasm32")))]
    pub(crate) fn automation_op(&mut self, line: &str) -> Value {
        // A test build checks that a change of the drawing has an undo step.
        #[cfg(all(test, not(target_arch = "wasm32")))]
        let undo_guard = super::update::undo_record_guard::begin_request(
            self,
            "automation",
            &serde_json::from_str::<Value>(line).unwrap_or(Value::Null),
        );
        let response = self.automation_op_unguarded(line);
        #[cfg(all(test, not(target_arch = "wasm32")))]
        super::update::undo_record_guard::end(self, undo_guard);
        response
    }

    #[cfg(any(test, not(target_arch = "wasm32")))]
    fn automation_op_unguarded(&mut self, line: &str) -> Value {
        // The plugin pump exists only on native targets (the plugins are
        // native processes); on wasm this is a no-op.
        #[cfg(not(target_arch = "wasm32"))]
        self.pump_plugin_requests();
        if let Ok(req) = serde_json::from_str::<Value>(line) {
            if req["protocol"].is_number() {
                let id = req["request_id"].clone();
                let (response, task) = self.control_request(req);
                if let Err(error) = self.drive_headless_task(task) {
                    return err(error);
                }
                if matches!(response["status"].as_str(), Some("accepted" | "running")) {
                    return self
                        .control_request(json!({"op":"operation","request_id":id}))
                        .0;
                }
                return response;
            }
        }
        let res = self.automation_op_inner(line);
        // Most automation ops mutate `Scene::selected` directly rather than
        // going through `update()` (`select` calls `deselect_all` /
        // `select_entity`, and `run` can erase the selected entities), so the
        // selection check has to run on this path too.
        #[cfg(not(target_arch = "wasm32"))]
        self.notify_plugins_selection_changed();
        #[cfg(not(target_arch = "wasm32"))]
        self.notify_plugins_document_changed();
        #[cfg(not(target_arch = "wasm32"))]
        self.publish_command_state();
        // The `new` / `open` / template ops replace a tab's whole document;
        // announce it on the same post-op boundary (API v9).
        #[cfg(not(target_arch = "wasm32"))]
        self.notify_plugins_document_opened();
        res
    }

    pub(super) fn automation_op_inner(&mut self, line: &str) -> Value {
        let req: Value = match serde_json::from_str(line) {
            Ok(v) => v,
            Err(e) => return err(format!("invalid JSON: {e}")),
        };
        let op = req["op"].as_str().unwrap_or("");
        let is_query = matches!(
            op,
            "state"
                | "hello"
                | "operation"
                | "events"
                | "commands"
                | "properties"
                | "measure"
                | "snap"
                | "grips"
                | "query"
                | "civil_station_offset"
                | "civil_surface_stats"
                | "list_objects"
                | "get_object"
                | "records"
                | "record_schema"
                | "capabilities"
                | "tools"
                | "entities"
                | "audit"
                | "layers"
                | "layouts"
                | "xrefs"
                | "ifc_elements"
                | "ifc_semantics"
                | "page_setup_get"
                | "header"
                | "history"
                | "xdata_get"
                | "get_selection"
                | "text_search"
                | "text_audit"
                | "blocks"
                | "block_instances"
                | "cad_get_blocks"
                | "cad_extract_block_instances"
                | "keytips"
                | "plugins"
                | "cui"
                | "plugin_panels"
                | "plugin_ops"
                | "plugin_commands"
                | "plugin_wait"
        );
        if !is_query && !self.control.enabled {
            return json!({
                "ok": false,
                "status": "failed",
                "code": "disabled",
                "error": "Automation is stopped. Enable it in OCS.",
            });
        }
        match op {
            "new" => {
                if self.tabs[self.active_tab].block_test.is_some() {
                    return err("Close Test Block before replacing the drawing.");
                }
                if self.tabs[self.active_tab].block_edit_history.is_some() {
                    return err("Close the block editor before replacing the drawing.");
                }
                if let Some(template) = req["template"].as_str() {
                    match self.apply_template(template) {
                        Ok(purged) => purged,
                        Err(error) => return error,
                    };
                    let mut summary = self.entity_summary();
                    if let Some(obj) = summary.as_object_mut() {
                        obj.insert("template".into(), json!(template));
                        obj.insert("purged".into(), json!(()));
                    }
                    return summary;
                }
                let i = self.active_tab;
                self.tabs[i].scene.reset_to_new_drawing();
                self.tabs[i].reset_automated_drawing_references();
                self.tabs[i].scene.models.material_base_dir = None;
                self.tabs[i].current_path = None;
                // The headless session starts on the welcome (Start) tab, which
                // blocks drawing commands; turn it into a real drawing.
                self.tabs[i].is_start = false;
                // A fresh document became resident (API v9): the post-op
                // boundary announces `DocumentOpened`.
                self.tabs[i].note_document_loaded(None);
                self.entity_summary()
            }
            #[cfg(not(target_arch = "wasm32"))]
            "open" => {
                if self.tabs[self.active_tab].block_test.is_some() {
                    return err("Close Test Block before replacing the drawing.");
                }
                if self.tabs[self.active_tab].block_edit_history.is_some() {
                    return err("Close the block editor before replacing the drawing.");
                }
                let Some(path) = req["path"].as_str() else {
                    return err("open: missing \"path\"");
                };
                let path_buf = PathBuf::from(path);
                crate::servers::allow_chosen(&path_buf);
                let bytes = match self.read_drawing(&path_buf) {
                    Ok(b) => b,
                    Err(e) => return err(format!("open: {e}")),
                };
                match crate::io::load_bytes_finalized(&path_buf, bytes) {
                    Ok(doc) => {
                        let i = self.active_tab;
                        self.tabs[i].scene.clear();
                        self.tabs[i].scene.session.document = doc;
                        self.tabs[i].reset_automated_drawing_references();
                        self.tabs[i].scene.sync_annotation_scale_from_header();
                        self.tabs[i].scene.bump_layout_epoch();
                        self.tabs[i].scene.bump_scale_epoch();
                        self.tabs[i].scene.bump_ucs_epoch();
                        self.tabs[i].scene.load_named_parameters_from_document();
                        self.tabs[i]
                            .scene
                            .load_parametric_constraints_from_document();
                        self.tabs[i].scene.models.material_base_dir = path_buf.parent().map(PathBuf::from);
                        crate::app::style_ops::ensure_standard_styles(
                            &mut self.tabs[i].scene.session.document,
                        );
                        self.tabs[i].adopt_saved_ucs_on_open();
                        self.tabs[i].current_path = Some(path_buf);
                        self.tabs[i].is_start = false;
                        // As the GUI open does: save stamps ORTHOMODE / OSMODE
                        // back from the app state.
                        self.adopt_header_sysvars(i);
                        self.tabs[i].scene.rebuild_derived_caches();
                        // Show it as it was saved, as the GUI open does. A save
                        // writes the layout, its view and the entered viewport.
                        self.open_saved_layout(i);
                        self.tabs[i].scene.restore_saved_camera();
                        self.adopt_view_display(i);
                        if let Some(viewport) = self.tabs[i].scene.saved_entered_viewport() {
                            let _ = self.update(Message::Space(crate::ui::messages::SpaceMsg::EnterViewport(viewport)));
                        }
                        // The opened document settled (API v9): the post-op
                        // boundary announces `DocumentOpened` once for this load.
                        self.tabs[i].note_document_loaded(None);
                        // DXEVAL: an open through automation compares the
                        // extraction tables as an open from the GUI does.
                        let _ = self.evaluate_extraction_tables(
                            i,
                            crate::app::commands::extraction_eval::EVENT_OPEN,
                            None,
                        );
                        self.report_refused_servers(i);
                        // What the reader could not read: a drawing that opened
                        // damaged must not pass for a whole one (#5814).
                        let damage: Vec<String> = self.tabs[i]
                            .scene
                            .session
                            .document
                            .notifications
                            .iter()
                            .filter(|n| n.notification_type == document::notification::NotificationType::Error)
                            .map(|n| n.message.clone())
                            .collect();
                        for message in &damage {
                            self.command_line.push_error(message);
                        }
                        let mut summary = self.entity_summary();
                        if !damage.is_empty() {
                            summary["recovered"] = json!(true);
                            summary["read_errors"] = json!(damage);
                        }
                        summary
                    }
                    Err(e) => err(format!("open: {e}")),
                }
            }
            #[cfg(target_arch = "wasm32")]
            "open" => err("open: use the browser file action"),
            "run" => {
                let cmd = req["cmd"].as_str().unwrap_or("").to_string();
                if cmd.is_empty() {
                    return err("run: missing \"cmd\"");
                }
                let i = self.active_tab;
                let before = self.tabs[i].scene.session.document.entities().count();
                let error_revision = self.command_line.error_revision;
                // Surfaces that are already open belong to an earlier line (or
                // another tab, or startup). Only what *this* line left open is
                // reported as a blocker, otherwise a finished command would keep
                // answering `waiting_input` because of someone else's editor and
                // a caller polling for `completed` would never get there.
                let editor_before = self.text_inline.is_some();
                let mtext_before = self.mtext_editor.is_some();
                let modal_before = self.active_modal.is_some();
                if let Err(error) = self.run_headless(&cmd) {
                    return err(error);
                }
                if self.command_line.error_revision != error_revision {
                    return err(self.command_line.last_error.clone().unwrap_or_default());
                }
                let i = self.active_tab;
                let after = self.tabs[i].scene.session.document.entities().count();
                // A command can finish with an interactive surface still open:
                // the in-place text editor (the `TEXT` content step), the MTEXT
                // editor, or a modal. Reporting `completed` there hides the fact
                // that nothing was committed, so reuse the `waiting_input`
                // vocabulary and name the blocker.
                let blocked_by: Option<String> = if self.tabs[i].active_cmd.is_some() {
                    Some("command".to_string())
                } else if let (false, Some(modal)) = (modal_before, self.active_modal.as_ref()) {
                    Some(format!("modal:{modal:?}"))
                } else if !editor_before && self.text_inline.is_some() {
                    Some("text_editor".to_string())
                } else if !mtext_before && self.mtext_editor.is_some() {
                    Some("mtext_editor".to_string())
                } else {
                    None
                };
                json!({
                    "ok": true,
                    "cmd": cmd,
                    "status": if blocked_by.is_some() { "waiting_input" } else { "completed" },
                    "blocked_by": blocked_by,
                    "entities": after,
                    "added": after as i64 - before as i64,
                    // Tokens no prompt ever asked for: leftover input is
                    // reported rather than dropped on the floor.
                    "unconsumed": self.command_line.unconsumed.clone(),
                })
            }
            "entities" => self.entity_summary(),
            "audit" => self.document_audit(&req),
            "query" => self.entity_query(self.active_tab, &req),
            "civil_station_offset" => crate::app::civil_query::civil_station_offset(
                &self.tabs[self.active_tab].scene.session.document,
                &req,
            ),
            "civil_surface_stats" => crate::app::civil_query::civil_surface_stats(
                &self.tabs[self.active_tab].scene.session.document,
                &req,
            ),
            "civil_surface_mesh" => crate::app::civil_query::civil_surface_mesh(
                &self.tabs[self.active_tab].scene.session.document,
                &req,
            ),
            "list_objects" => crate::app::objects_query::list_objects(
                &self.tabs[self.active_tab].scene.session.document,
                &req,
            ),
            "get_object" => crate::app::objects_query::get_object(
                &self.tabs[self.active_tab].scene.session.document,
                &req,
            ),
            "text_search" => self.automation_text_search(&req),
            "text_audit" => self.automation_text_audit(&req),
            "text_replace" => self.automation_text_replace(&req),
            "blocks" | "block_instances" | "cad_get_blocks" | "cad_extract_block_instances" => {
                self.automation_blocks(&req)
            }
            "records" => self.record_query(&req),
            "record_schema" => self.record_schema(&req),
            "capabilities" => self.record_capabilities(),
            "layouts" => layout_listing(&self.tabs[self.active_tab].scene),
            "xrefs" => self.control_xrefs(&req),
            "ifc_elements" => self.control_ifc_elements(&req),
            "ifc_semantics" => self.control_ifc_semantics(&req),
            "page_setup_get" => page_setup_read(
                &self.tabs[self.active_tab].scene,
                req["layout"].as_str().unwrap_or(""),
            )
            .unwrap_or_else(|error| error),
            "layers" => {
                let i = self.active_tab;
                let offset = req["offset"].as_u64().unwrap_or(0) as usize;
                let limit = req["limit"].as_u64().unwrap_or(1000).min(10_000) as usize;
                let count = self.tabs[i].scene.session.document.layers.iter().count();
                let layers: Vec<Value> = self.tabs[i]
                    .scene
                    .session.document
                    .layers
                    .iter()
                    .skip(offset)
                    .take(limit)
                    .map(|l| {
                        let mut o = json!({
                            "name": l.name,
                            "off": l.is_off(),
                            "frozen": l.is_frozen(),
                            "locked": l.is_locked(),
                            "plottable": l.is_plottable,
                            "transparency": (l.transparency.as_percent() * 100.0).round() as u64,
                            "description": l.description,
                            "linetype": l.line_type,
                            "plot_style": l.plot_style,
                        });
                        let m = o.as_object_mut().expect("json object");
                        if let Some(aci) = l.color.index() {
                            m.insert("color".into(), json!(aci));
                        }
                        if let Some((r, g, b)) = l.color.rgb() {
                            m.insert("rgb".into(), json!([r, g, b]));
                        }
                        o
                    })
                    .collect();
                json!({
                    "ok": true,
                    "current": self.tabs[i].scene.session.document.header.current_layer_name,
                    "count": count,
                    "next_offset": (offset + layers.len() < count).then_some(offset + layers.len()),
                    "layers": layers,
                })
            }
            "header" => {
                let h = &self.tabs[self.active_tab].scene.session.document.header;
                json!({
                    "ok": true,
                    "current_layer": h.current_layer_name,
                    "current_text_style": h.current_text_style_name,
                    "insertion_units": h.insertion_units,
                    "pdmode": h.point_display_mode,
                    "pdsize": h.point_display_size,
                    "ltscale": h.linetype_scale,
                    "annotation_scale_value": h.annotation_scale_value,
                })
            }
            "undo" => {
                let _ = self.update(super::Message::History(HistoryMsg::Undo));
                self.entity_summary()
            }
            "redo" => {
                let _ = self.update(super::Message::History(HistoryMsg::Redo));
                self.entity_summary()
            }
            "select" => {
                let i = self.active_tab;
                // By explicit handles (hex, as returned by `query`). An entity
                // inside a block definition is not selectable on its own,
                // except in the definition the editor has open.
                let explicit: Vec<document::Handle> = req["handles"]
                    .as_array()
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|h| h.as_str())
                            .filter_map(|h| {
                                let h = h
                                    .strip_prefix("0x")
                                    .or_else(|| h.strip_prefix("0X"))
                                    .unwrap_or(h);
                                u64::from_str_radix(h, 16).ok().map(document::Handle::new)
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let scene = &self.tabs[i].scene;
                let inside = definition_members(&scene.session.document);
                // The definition open in the editor is the space being
                // authored: its children are selectable there, like a pick in
                // the viewport. Membership is the record's own list, so a
                // child whose stored owner is null is still recognised, and
                // every other definition's children stay out of reach.
                let editing: std::collections::HashSet<document::Handle> = scene
                    .block_edit.block_edit_block
                    .map_or_else(Default::default, |definition| {
                        scene
                            .session.document
                            .block_records
                            .iter()
                            .find(|record| record.handle == definition)
                            .map(|record| record.entity_handles.iter().copied().collect())
                            .unwrap_or_default()
                    });
                let refused: Vec<String> = explicit
                    .iter()
                    .filter(|h| inside.contains(h) && !editing.contains(h))
                    .map(|h| format!("{:X}", h.value()))
                    .collect();
                if !refused.is_empty() {
                    return err(format!(
                        "select: inside a block definition, not selectable: {}",
                        refused.join(", ")
                    ));
                }
                self.tabs[i].scene.session.deselect_all();
                for h in explicit {
                    self.tabs[i].scene.select_entity(h, false);
                }
                // Or by a window / crossing box in world XY, through the
                // viewport's own box test.
                if let Some(window) = req["window"].as_array() {
                    let corner = |index: usize| window.get(index).and_then(Value::as_f64);
                    let (Some(x1), Some(y1), Some(x2), Some(y2)) =
                        (corner(0), corner(1), corner(2), corner(3))
                    else {
                        return err("select: window needs [x1, y1, x2, y2]");
                    };
                    let crossing = req["crossing"].as_bool().unwrap_or(false);
                    let (vw, vh) = self.tabs[i].scene.selection.borrow().view.vp_size;
                    // Like a pointer selection, project and pick in the same
                    // pane. In MSPACE the sheet camera sees paper coordinates.
                    let scene = &self.tabs[i].scene;
                    let (edit_cam, tile) = match scene.viewport_edit_frame((vw, vh)) {
                        Some((camera, rect)) => (Some(camera), rect),
                        None => (None, scene.active_model_tile_bounds(vw, vh)),
                    };
                    let bounds = iced::Rectangle {
                        width: tile.width,
                        height: tile.height,
                        ..iced::Rectangle::default()
                    };
                    let screen = |x: f64, y: f64| {
                        let point = glam::DVec3::new(x, y, 0.0);
                        match &edit_cam {
                            Some(camera) => camera.project(point, bounds),
                            None => scene.view_state.camera.borrow().project(point, bounds),
                        }
                    };
                    let (Some(a), Some(p)) = (screen(x1, y1), screen(x2, y2)) else {
                        return err("select: the window is not in view");
                    };
                    let (mut handles, _) = self.box_selection_handles(
                        i,
                        &edit_cam,
                        bounds,
                        iced::Point::new(a.x, a.y),
                        iced::Point::new(p.x, p.y),
                        crossing,
                    );
                    handles.retain(|&h| self.tabs[i].scene.passes_selection_filter(h));
                    self.tabs[i].scene.select_entities(&handles);
                    self.tabs[i].scene.expand_selection_for_groups(&handles);
                }
                // Or by type / layer.
                let type_filter = req["type"].as_str();
                let layer_filter = req["layer"].as_str();
                if type_filter.is_some() || layer_filter.is_some() {
                    // Only what the current space draws: an entity inside a
                    // block definition is not selectable on its own.
                    let scene = &self.tabs[i].scene;
                    let space = scene.current_layout_block_handle_pub();
                    let listed: std::collections::HashSet<document::Handle> = scene
                        .session.document
                        .block_records
                        .iter()
                        .find(|record| record.handle == space)
                        .map(|record| record.entity_handles.iter().copied().collect())
                        .unwrap_or_default();
                    let handles: Vec<document::Handle> = scene
                        .session.document
                        .entities()
                        .filter(|e| {
                            e.common().owner_handle == space || listed.contains(&e.common().handle)
                        })
                        .filter(|e| type_filter.is_none_or(|t| entity_type_matches(e, t)))
                        .filter(|e| layer_filter.is_none_or(|l| e.common().layer == l))
                        .map(|e| e.common().handle)
                        .collect();
                    for h in handles {
                        self.tabs[i].scene.select_entity(h, false);
                    }
                }
                json!({ "ok": true, "selected": self.tabs[i].scene.selected_entities().len() })
            }
            "save" => {
                if let Some(refusal) = self.read_only_save_refusal() {
                    return refusal;
                }
                if self.tabs[self.active_tab].block_test.is_some() {
                    return err("Test Block is temporary and cannot be saved.");
                }
                let i = self.active_tab;
                let path = req["path"]
                    .as_str()
                    .map(PathBuf::from)
                    .or_else(|| self.tabs[i].current_path.clone());
                let Some(path) = path else {
                    return err("save: no \"path\" and the document has none");
                };
                if let Some(session) = &self.tabs[i].ifccad_session {
                    if let Err(error) = session.check_destination(
                        &self.tabs[i].scene.session.document,
                        path.extension()
                            .and_then(|ext| ext.to_str())
                            .unwrap_or_default(),
                    ) {
                        return err(format!("save: {error}"));
                    }
                }
                // A .dwt target is written as DWG bytes through a hidden
                // scratch file and renamed afterwards — DWT is a DWG-family
                // file, and the plain io path keeps no locks on the scratch.
                if path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("dwt"))
                {
                    let scratch = path.with_file_name(format!(
                        ".{}.tmp.dwg",
                        path.file_name().unwrap().to_string_lossy()
                    ));
                    self.tabs[i].scene.update_fields(2, None);
                    let document = self.tabs[i].document_for_save();
                    if let Err(e) = crate::io::save(&document, &scratch) {
                        return err(format!("save: {e}"));
                    }
                    if let Err(e) = std::fs::rename(&scratch, &path) {
                        return err(format!("save: rename to .dwt failed: {e}"));
                    }
                    return json!({ "ok": true, "saved": path.to_string_lossy() });
                }
                let default_is_dxf = crate::io::source_is_dxf(
                    self.tabs[i].current_path.as_deref(),
                    &self.tabs[i].scene.session.document,
                );
                let (version, is_dxf) = match requested_save_target(
                    &req,
                    self.tabs[i].scene.session.document.version,
                    default_is_dxf,
                    Some(&path),
                ) {
                    Ok(target) => target,
                    Err(error) => return err(format!("save: {error}")),
                };
                let losses = SaveLosses::of(&self.tabs[i].scene.session.document, version, is_dxf);
                let dropped = losses.dropped;
                if !losses.lossless() && req["allow_lossy"].as_bool() != Some(true) {
                    return err(format!("save: {}", losses.refusal()));
                }
                #[cfg(not(target_arch = "wasm32"))]
                let result =
                    self.save_tab_synchronously_protected_as(i, path.clone(), version, true, false);
                #[cfg(target_arch = "wasm32")]
                let result = crate::io::save(&self.tabs[i].scene.session.document, &path)
                    .map_err(crate::io::SaveFailure::other);
                match result {
                    Ok(()) => {
                        json!({
                            "ok": true,
                            "saved": path.to_string_lossy(),
                            "target_format": if is_dxf { "dxf" } else { "dwg" },
                            "target_version": format!("{version:?}"),
                            "dropped_on_save": dropped,
                            "dropped_records": losses.records_json(),
                            "mtext_losses": losses.mtext_json(),
                        })
                    }
                    Err(e) => err(format!("save: {e}")),
                }
            }
            "plugin_panels" => self.plugin_panels_read(&req),
            "plugin_ops" => self.plugin_ops_read(),
            // The declared-command reads and run (S07) need the plugin
            // process surface, which the web build has none of.
            #[cfg(not(target_arch = "wasm32"))]
            "plugin_commands" => self.plugin_commands_read(),
            #[cfg(not(target_arch = "wasm32"))]
            "plugin_wait" => self.plugin_wait(&req),
            #[cfg(not(target_arch = "wasm32"))]
            "plugin_command" => self.plugin_command_run(&req),
            "plugin_panel_action" => self.plugin_panel_action(&req),
            "" => err("missing \"op\""),
            other => err(format!("unknown op: {other}")),
        }
    }

    /// API v47: the host's operation registry, the same catalog a plugin
    /// reads with the op `ops.catalog@1`, plus the kind-catalog fingerprint
    /// (S03a) a plugin caches `entity.describe@1` answers against and the
    /// host's read-grant maxima (S03d). A read; nothing is recorded.
    pub(super) fn plugin_ops_read(&self) -> Value {
        let ops = crate::plugin::ops::catalog_entries();
        json!({
            "ok": true,
            "ops": ops,
            "catalog_fingerprint": crate::plugin::ops::catalog_fingerprint(),
            "read_grant": crate::plugin::ops::read_grant_maxima(),
            "next": "A plugin runs an op with HostApi::op_invoke; this read lists the same \
                     registry, with the fingerprint of the kind catalog a plugin caches against \
                     and the read-grant maxima the object-data reads spend against.",
        })
    }

    /// API v47 (S07): the declared commands of every loaded plugin — the
    /// same list a plugin reads for itself with the op `ops.commands@1`,
    /// each entry carrying the owning plugin id, the argument schema as
    /// declared (JSON, `null` when the command takes none) and the undo
    /// label, so a script can run the command with correct arguments.
    /// A read; nothing is recorded.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn plugin_commands_read(&self) -> Value {
        let plugins = crate::plugin::ops::declared_commands_all(
            &|id: &str| self.plugin_ui.disabled_plugins.contains(id),
        );
        let commands: Vec<Value> = plugins
            .iter()
            .flat_map(|(plugin_id, commands)| {
                commands.iter().map(move |command| {
                    json!({
                        "plugin": plugin_id,
                        "id": command.id,
                        "title": command.title,
                        "kind": command.kind.as_str(),
                        "op": command.op,
                        "input_schema": command.input_schema,
                        "undo_label": command.undo_label,
                        "applies_to": command.applies_to,
                        "ribbon": command.ribbon.as_ref().map(|binding| json!({
                            "tab": binding.tab,
                            "group": binding.group,
                            "size": binding.size.as_str(),
                        })),
                        "quad": command.quad,
                        "recipe_steps": command.recipe.as_ref().map(|recipe| recipe.len()),
                    })
                })
            })
            .collect();
        json!({
            "ok": true,
            "commands": commands,
            "next": "Run a declared HostOp or Recipe command with plugin_command \
                     (plugin_id, command, args); a Recipe run's steps are the host's own, \
                     the listing names them by count. A Command kind runs through the \
                     plugin dispatch (op run).",
        })
    }

    /// API v47 (S07): runs one declared `HostOp` command of one plugin. The
    /// arguments are validated against the command's schema with per-field
    /// reasons, and the operation runs under the declaring plugin's
    /// identity — so its write capabilities apply — with the command's undo
    /// label. A plugin the user turned off and one whose process is gone
    /// are refused first, the way the list read and `plugin_call` refuse
    /// them. A `Command` kind is refused with the route that already
    /// works: the plugin carries it out itself through the dispatch. A
    /// command with an `applies_to` list runs only when the active tab's
    /// selection carries one of its kinds (the invocation check the plan
    /// gives; the placed buttons are enabled on the same verdict).
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn plugin_command_run(&mut self, req: &Value) -> Value {
        const OP: &str = "plugin_command";
        let Some(plugin_id) = req["plugin_id"].as_str() else {
            return err(format!("{OP}: missing \"plugin_id\""));
        };
        let Some(command_id) = req["command"].as_str() else {
            return err(format!("{OP}: missing \"command\""));
        };
        let command = match self.plugin_command_resolved(plugin_id, command_id) {
            Ok(command) => command,
            Err(reason) => return err(format!("{OP}: {reason}")),
        };
        if command.op.is_none() && command.kind != ocs_plugin_api::ops::DeclaredCommandKind::Recipe {
            return err(format!(
                "{OP}: command {command_id:?} is a Command kind the plugin carries out \
                 itself; send it through the existing dispatch: \
                 {{\"op\":\"run\",\"cmd\":\"{}\"}}",
                command.id
            ));
        }
        if let Err(reason) = self.plugin_command_applies_verdict(plugin_id, &command) {
            return err(format!("{OP}: {reason}"));
        }
        let args = match req.get("args") {
            None | Some(Value::Null) => json!({}),
            Some(args) if args.is_object() => args.clone(),
            Some(_) => return err(format!("{OP}: \"args\" must be a JSON object")),
        };
        self.plugin_command_run_core(plugin_id, &command, args)
    }

    /// The checks the bridge run and the placed commands' route share
    /// (stage S07): the plugin is enabled and alive, and it declares the
    /// command. Each refusal names what it refused, the way the list read
    /// and `plugin_call` refuse.
    #[cfg(not(target_arch = "wasm32"))]
    fn plugin_command_resolved(
        &self,
        plugin_id: &str,
        command_id: &str,
    ) -> Result<ocs_plugin_api::ops::DeclaredCommand, String> {
        if self.plugin_ui.disabled_plugins.contains(plugin_id) {
            return Err(format!(
                "plugin {plugin_id:?} is disabled; its commands are refused \
                 until it is enabled"
            ));
        }
        let running = crate::plugin::external::with_manager(|manager| {
            manager
                .process(plugin_id)
                .is_some_and(|process| process.is_alive())
        });
        // A test's installed declarations stand in for a live process;
        // production never reads the stand-ins.
        #[cfg(test)]
        let running = running || crate::plugin::writes::test_declarations(plugin_id).is_some();
        if !running {
            return Err(format!(
                "plugin {plugin_id:?} is not running; plugin_commands lists the \
                 commands of the plugins that are"
            ));
        }
        crate::plugin::ops::declared_command_of(plugin_id, command_id).ok_or_else(|| {
            format!(
                "plugin {plugin_id:?} declares no command {command_id:?}; \
                 plugin_commands lists what is declared"
            )
        })
    }

    /// The `applies_to` invocation check (stage S07): a command that names
    /// kinds runs only when the active tab's selection carries one of them.
    /// The verdict the placed buttons' enable state applies too, so a run
    /// that arrives here despite a stale state is refused with the reason.
    #[cfg(not(target_arch = "wasm32"))]
    fn plugin_command_applies_verdict(
        &self,
        plugin_id: &str,
        command: &ocs_plugin_api::ops::DeclaredCommand,
    ) -> Result<(), String> {
        if command.applies_to.is_empty() {
            return Ok(());
        }
        let kinds = self
            .tabs
            .get(self.active_tab)
            .map(|tab| {
                let handles = tab.scene.selected_handles_in_order();
                crate::plugin::bindings::selection_kinds(&tab.scene.session.document, &handles)
            })
            .unwrap_or_default();
        if crate::plugin::bindings::command_applies(command, &kinds) {
            return Ok(());
        }
        Err(format!(
            "command {:?} of plugin {plugin_id:?} does not apply to the current \
             selection: it applies to the kinds {:?}",
            command.id, command.applies_to,
        ))
    }

    /// Stage S07: the placed declared commands' route. The ribbon buttons
    /// and the context-menu entries the host places dispatch the
    /// `plugincommand:` scheme, and typed input that names it arrives here
    /// the same way. The shared checks run first (identity, liveness, the
    /// `applies_to` kinds against the active selection), then:
    ///
    /// - a `HostOp` runs its op with no arguments through the registry — a
    ///   schema that needs arguments answers with its per-field reasons;
    /// - a `Command` kind is handed to the ordinary command dispatch, the
    ///   existing route the declaring plugin carries its own commands out
    ///   through.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn plugin_command_ui_run(&mut self, cmd: &str) -> Task<Message> {
        let unknown = |app: &mut Self| {
            app.command_line
                .push_error(crate::tf!("Unknown command: {cmd}").as_ref());
            Task::none()
        };
        let Some((plugin_id, command_id)) = crate::plugin::bindings::split_plugin_command(cmd)
        else {
            return unknown(self);
        };
        // The canonical ids: the scheme may arrive uppercased from the
        // command line, and the ids are the same in any letter case.
        let Some((plugin_id, command_id)) =
            crate::plugin::bindings::canonical_plugin_command(plugin_id, command_id)
        else {
            let reason = format!("Unknown command: {cmd} (no loaded plugin declares it)");
            self.command_line.push_error(crate::tf!("{reason}").as_ref());
            return Task::none();
        };
        let command = match self.plugin_command_resolved(&plugin_id, &command_id) {
            Ok(command) => command,
            Err(reason) => {
                let reason = format!("Unknown command: {cmd} ({reason})");
                self.command_line.push_error(crate::tf!("{reason}").as_ref());
                return Task::none();
            }
        };
        if let Err(reason) = self.plugin_command_applies_verdict(&plugin_id, &command) {
            self.command_line.push_error(crate::tf!("{reason}").as_ref());
            return Task::none();
        }
        match command.kind {
            ocs_plugin_api::ops::DeclaredCommandKind::Command => {
                // The plugin carries it out itself: the ordinary dispatch
                // reaches the declaring plugin's own command handler, with
                // the suspension and undo rules the dispatch applies.
                self.update(Message::Command(command.id))
            }
            ocs_plugin_api::ops::DeclaredCommandKind::HostOp => {
                let result = self.plugin_command_run_core(&plugin_id, &command, json!({}));
                if result["ok"] != true {
                    let from_items = || {
                        result["results"].as_array().and_then(|results| {
                            results.iter().find_map(|result| {
                                result["message"].as_str().map(|message| {
                                    format!(
                                        "{}: {}",
                                        result["code"].as_str().unwrap_or("?"),
                                        message
                                    )
                                })
                            })
                        })
                    };
                    let error = match result["error"].as_str() {
                        Some(error) => Some(error.to_owned()),
                        None => from_items(),
                    };
                    if let Some(error) = error {
                        self.command_line.push_error(crate::tf!("{error}").as_ref());
                    }
                }
                Task::none()
            }
            ocs_plugin_api::ops::DeclaredCommandKind::Recipe => {
                // The host runs the recipe itself (API v54, S04): no op id
                // rides it and no arguments the route carries — the
                // schema-validated `{}` is the recipe's argumentless form,
                // so a recipe that references arguments refuses with the
                // schema's own per-field reasons. The run answers through
                // the same core route; a refusal's reasons reach the
                // command line with the step that carries them.
                let result = self.plugin_command_run_core(&plugin_id, &command, json!({}));
                if result["ok"] != true {
                    let from_items = || {
                        result["results"].as_array().and_then(|results| {
                            results.iter().find_map(|result| {
                                result["message"].as_str().map(|message| {
                                    format!(
                                        "{}: {}",
                                        result["code"].as_str().unwrap_or("?"),
                                        message
                                    )
                                })
                            })
                        })
                    };
                    let error = match result["error"].as_str() {
                        Some(error) => Some(error.to_owned()),
                        None => from_items(),
                    };
                    if let Some(error) = error {
                        self.command_line.push_error(crate::tf!("{error}").as_ref());
                    }
                }
                Task::none()
            }
        }
    }

    /// The op run the bridge and the placed commands' route share: the
    /// arguments against the command's schema, then one registry request
    /// under the declaring plugin's identity with the command's undo
    /// label. Answers the bridge's JSON shape.
    #[cfg(not(target_arch = "wasm32"))]
    fn plugin_command_run_core(
        &mut self,
        plugin_id: &str,
        command: &ocs_plugin_api::ops::DeclaredCommand,
        args: Value,
    ) -> Value {
        const OP: &str = "plugin_command";
        let Some(op_id) = command.op.as_deref() else {
            let recipe = match command.recipe.as_ref() {
                Some(recipe) => recipe,
                None => {
                    return err(format!(
                        "{OP}: command {:?} carries no op and no recipe",
                        command.id
                    ));
                }
            };
            // (S04) The recipe's own run: the arguments against the
            // command's schema, then the recipe's steps under the declaring
            // plugin's identity, in the undo step the command's undo label
            // names. One item answers for the whole run.
            if let Some(schema) = &command.input_schema {
                if let Err(reason) =
                    crate::plugin::ops::validate_command_arguments(&command.id, schema, &args)
                {
                    return err(format!("{OP}: {reason}"));
                }
            }
            let tab = self.active_tab;
            let mut session = crate::app::plugin_host::HostSession::new(self, tab);
            let mut context = crate::plugin::ops::OpContext {
                plugin_id,
                session: &mut session,
            };
            let recipe = recipe.clone();
            let response = match crate::plugin::recipes::run_recipe(&mut context, command, &args) {
                Ok(response) => response,
                Err(message) => return err(format!("{OP}: {message}")),
            };
            let mut results = Vec::with_capacity(response.results.len());
            let mut refused = 0usize;
            for result in &response.results {
                match &result.outcome {
                    ocs_plugin_api::ops::OpItemOutcome::Applied { summary_json } => {
                        results.push(json!({
                            "item_id": result.item_id,
                            "outcome": "applied",
                            "summary": serde_json::from_str::<Value>(summary_json.as_str())
                                .unwrap_or(Value::Null),
                        }));
                    }
                    ocs_plugin_api::ops::OpItemOutcome::Rejected {
                        code,
                        message,
                        field_errors,
                    } => {
                        refused += 1;
                        results.push(json!({
                            "item_id": result.item_id,
                            "outcome": "rejected",
                            "code": code,
                            "message": message,
                            "field_errors": field_errors.iter().map(|error| json!({
                                "path": error.path,
                                "code": error.code,
                                "message": error.message,
                            })).collect::<Vec<Value>>(),
                        }));
                    }
                }
            }
            drop(session);
            let _ = recipe;
            return json!({
                "ok": refused == 0 && !results.is_empty(),
                "plugin": plugin_id,
                "command": command.id,
                "results": results,
                "undo_step": response.undo_step.as_ref().map(|step| json!({
                    "step_id": step.step_id,
                    "label": step.label,
                })),
            });
        };
        if let Some(schema) = &command.input_schema {
            if let Err(reason) =
                crate::plugin::ops::validate_command_arguments(&command.id, schema, &args)
            {
                return err(format!("{OP}: {reason}"));
            }
        }
        let args_json = serde_json::to_string(&args).unwrap_or_else(|_| "{}".to_owned());
        let mut request = ocs_plugin_api::ops::OpRequest::new(
            next_bridge_command_request_id(),
            op_id,
            0,
            args_json,
        );
        if ocs_plugin_api::ops::find_op(op_id).is_some_and(|op| op.effect.accepts_undo()) {
            request.undo = Some(ocs_plugin_api::ops::OpUndo {
                label: command.undo_label.clone(),
                mode: ocs_plugin_api::ops::OpUndoMode::Auto,
            });
        }
        let tab = self.active_tab;
        let mut session = crate::app::plugin_host::HostSession::new(self, tab);
        let mut context = crate::plugin::ops::OpContext {
            plugin_id,
            session: &mut session,
        };
        let response = match crate::plugin::ops::invoke(&mut context, &request) {
            Ok(response) => response,
            Err(message) => return err(format!("{OP}: {message}")),
        };
        // The session's drop releases its snapshot store and the tab borrow;
        // nothing below touches `self`.
        drop(session);
        let mut results = Vec::with_capacity(response.results.len());
        let mut refused = 0usize;
        for result in &response.results {
            match &result.outcome {
                ocs_plugin_api::ops::OpItemOutcome::Applied { summary_json } => {
                    results.push(json!({
                        "item_id": result.item_id,
                        "outcome": "applied",
                        "summary": serde_json::from_str::<Value>(summary_json)
                            .unwrap_or(Value::Null),
                    }));
                }
                ocs_plugin_api::ops::OpItemOutcome::Rejected {
                    code,
                    message,
                    field_errors,
                } => {
                    refused += 1;
                    results.push(json!({
                        "item_id": result.item_id,
                        "outcome": "rejected",
                        "code": code,
                        "message": message,
                        "field_errors": field_errors.iter().map(|error| json!({
                            "path": error.path,
                            "code": error.code,
                            "message": error.message,
                        })).collect::<Vec<Value>>(),
                    }));
                }
            }
        }
        json!({
            "ok": refused == 0 && !results.is_empty(),
            "plugin": plugin_id,
            "command": command.id,
            "op": op_id,
            "results": results,
            "undo_step": response.undo_step.as_ref().map(|step| json!({
                "step_id": step.step_id,
                "label": step.label,
            })),
        })
    }

    /// Bounded reads of the plugin panel surfaces (api v29, S08): the
    /// automation facade's `plugin_panels`. Without panel_id: one summary
    /// line per surface (owner + per-tier revision and counts). With
    /// panel_id: one tier's detail — scene counts only, widget/table rows
    /// as keyed pages (`after` cursor + `next` continuation) that never
    /// materialize more than the page.
    pub(super) fn plugin_panels_read(&self, req: &Value) -> Value {
        let Some(panel_id) = req["panel_id"].as_str() else {
            let panels: Vec<Value> = self
                .panel_surfaces
                .surface_summaries()
                .into_iter()
                .map(|s| {
                    let mut entry = json!({
                        "panel_id": s.panel_id,
                        "owner": s.owner,
                    });
                    if let Some((revision, elements)) = s.scene {
                        entry["tiers"]["scene"] =
                            json!({"revision": revision, "elements": elements});
                    }
                    if let Some((revision, rows)) = s.widgets {
                        entry["tiers"]["widgets"] = json!({"revision": revision, "rows": rows});
                    }
                    if let Some((revision, rows, columns)) = s.tables {
                        entry["tiers"]["tables"] =
                            json!({"revision": revision, "rows": rows, "columns": columns});
                    }
                    entry
                })
                .collect();
            return json!({
                "ok": true,
                "panels": panels,
                "next": "Pass panel_id for one surface's bounded detail; plugin_panel_action activates an element.",
            });
        };
        self.plugin_panels_detail(panel_id, req)
    }

    /// One panel's tier detail (see `plugin_panels_read`).
    fn plugin_panels_detail(&self, panel_id: &str, req: &Value) -> Value {
        let tier = req["tier"].as_str().map(|tier| tier.to_ascii_lowercase());
        let tier = tier.as_deref().or({
            // Default to the panel's first published tier.
            if self.panel_surfaces.scene_any_owner(panel_id).is_some() {
                Some("scene")
            } else if self.panel_surfaces.widget_any_owner(panel_id).is_some() {
                Some("widgets")
            } else if self.panel_surfaces.table_any_owner(panel_id).is_some() {
                Some("tables")
            } else {
                None
            }
        });
        let Some(tier) = tier else {
            return err(format!("plugin_panels: no surface for panel {panel_id}"));
        };
        let rows_limit = req["rows"].as_u64().unwrap_or(50).min(200) as usize;
        let after = req["after"].as_u64().map(ocs_plugin_api::scene::StableId);
        match tier {
            "scene" => {
                let Some(scene) = self.panel_surfaces.scene_any_owner(panel_id) else {
                    return err(format!(
                        "plugin_panels: panel {panel_id} has no scene surface"
                    ));
                };
                let mut by_type = json!({"group": 0, "rect": 0, "path": 0, "text": 0});
                fn count(element: &ocs_plugin_api::scene::SceneElement, by_type: &mut Value) {
                    match element {
                        ocs_plugin_api::scene::SceneElement::Group { children, .. } => {
                            by_type["group"] = json!(by_type["group"].as_u64().unwrap_or(0) + 1);
                            for child in children {
                                count(child, by_type);
                            }
                        }
                        ocs_plugin_api::scene::SceneElement::Rect { .. } => {
                            by_type["rect"] = json!(by_type["rect"].as_u64().unwrap_or(0) + 1);
                        }
                        ocs_plugin_api::scene::SceneElement::Path { .. } => {
                            by_type["path"] = json!(by_type["path"].as_u64().unwrap_or(0) + 1);
                        }
                        ocs_plugin_api::scene::SceneElement::Text { .. } => {
                            by_type["text"] = json!(by_type["text"].as_u64().unwrap_or(0) + 1);
                        }
                    }
                }
                for element in &scene.elements {
                    count(element, &mut by_type);
                }
                json!({
                    "ok": true,
                    "panel_id": panel_id,
                    "tier": "scene",
                    "revision": scene.revision.0,
                    "elements": scene.elements.len(),
                    "by_type": by_type,
                    "note": "Scene surfaces expose counts; activate an element with plugin_panel_action.",
                })
            }
            "widgets" => {
                let Some(surface) = self.panel_surfaces.widget_any_owner(panel_id) else {
                    return err(format!(
                        "plugin_panels: panel {panel_id} has no widget surface"
                    ));
                };
                // Keyed page over the row map in StableId order (the same
                // order the keyed page installs read back in): never more
                // than the page, cursor-continuable.
                let start: std::ops::Bound<ocs_plugin_api::scene::StableId> = match after {
                    Some(id) => std::ops::Bound::Excluded(id),
                    None => std::ops::Bound::Unbounded,
                };
                let mut rows_json = Vec::with_capacity(rows_limit.min(surface.rows.len()));
                let mut last: Option<ocs_plugin_api::scene::StableId> = None;
                let mut more = false;
                for (id, row) in surface.rows.range::<ocs_plugin_api::scene::StableId, _>((
                    start,
                    std::ops::Bound::Unbounded,
                )) {
                    if rows_json.len() >= rows_limit {
                        more = true;
                        break;
                    }
                    let children = match &row.children {
                        ocs_plugin_api::widget::WidgetChildren::Leaf => json!("leaf"),
                        ocs_plugin_api::widget::WidgetChildren::Unloaded => json!("unloaded"),
                        ocs_plugin_api::widget::WidgetChildren::Loaded(children) => {
                            json!(children.iter().map(|c| c.0).collect::<Vec<u64>>())
                        }
                    };
                    rows_json.push(json!({
                        "id": id.0,
                        "label": row.label,
                        "children": children,
                        "action": row.action,
                    }));
                    last = Some(*id);
                }
                json!({
                    "ok": true,
                    "panel_id": panel_id,
                    "tier": "widgets",
                    "revision": surface.revision.0,
                    "total_rows": surface.rows.len(),
                    "rows": rows_json,
                    "next": last.filter(|_| more).map(|id| json!({
                        "after": id.0,
                        "note": "Pass as `after` with the same rows page size."
                    })).unwrap_or(json!(null)),
                })
            }
            "tables" => {
                let Some(surface) = self.panel_surfaces.table_any_owner(panel_id) else {
                    return err(format!(
                        "plugin_panels: panel {panel_id} has no table surface"
                    ));
                };
                let columns: Vec<Value> = surface
                    .columns
                    .iter()
                    .map(|column| json!({"id": column.id.0, "label": column.label}))
                    .collect();
                // Paged rows in the surface's own `order` (positioned
                // semantics), cursor = the last returned row id.
                let start_index = match after {
                    Some(id) => surface
                        .order
                        .iter()
                        .position(|row_id| *row_id == id)
                        .map_or(surface.order.len(), |index| index + 1),
                    None => 0,
                };
                let page: Vec<&ocs_plugin_api::scene::StableId> = surface
                    .order
                    .get(start_index..)
                    .unwrap_or(&[])
                    .iter()
                    .take(rows_limit)
                    .collect();
                let mut rows_json = Vec::with_capacity(page.len());
                for row_id in &page {
                    let cells = surface
                        .rows
                        .get(*row_id)
                        .map(|cells| cells.iter().map(cell_value_json).collect::<Vec<Value>>())
                        .unwrap_or_default();
                    rows_json.push(json!({"id": row_id.0, "cells": cells}));
                }
                let remaining = surface.order.len().saturating_sub(start_index);
                let more = remaining > page.len();
                let next = page.last().filter(|_| more).map(|id| {
                    json!({
                        "after": id.0,
                        "note": "Pass as `after` with the same rows page size."
                    })
                });
                json!({
                    "ok": true,
                    "panel_id": panel_id,
                    "tier": "tables",
                    "revision": surface.revision.0,
                    "total_rows": surface.rows.len(),
                    "columns": columns,
                    "rows": rows_json,
                    "next": next.unwrap_or(json!(null)),
                })
            }
            other => err(format!(
                "plugin_panels: unknown tier {other} (scene | widgets | tables)"
            )),
        }
    }

    /// Activate one element of a plugin panel surface (api v29, S08): the
    /// automation facade's `plugin_panel_action`. Routes through the SAME
    /// [`PanelEventRouter`](crate::app::panel_events::PanelEventRouter)
    /// constructors the GUI gestures use, then delivers owner-targeted via
    /// the same `publish_surface_event_to_plugin` — so an MCP-triggered
    /// activation is the GUI-triggered event, by construction (and by the
    /// recorded-dispatch equivalence test).
    pub(super) fn plugin_panel_action(&mut self, req: &Value) -> Value {
        let Some(panel_id) = req["panel_id"].as_str() else {
            return err("plugin_panel_action: missing panel_id");
        };
        let Some(raw_element) = req["element"].as_u64() else {
            return err("plugin_panel_action: missing element (stable id)");
        };
        let element = ocs_plugin_api::scene::StableId(raw_element);
        let Some(registered) = self.plugin_panels.get(panel_id) else {
            return err(format!(
                "plugin_panel_action: unknown panel {panel_id} (not registered)"
            ));
        };
        let Some(owner) = registered.owner_plugin_id.as_deref() else {
            return err(format!(
                "plugin_panel_action: panel {panel_id} has no owning plugin"
            ));
        };
        // The element must exist in the surface the kind addresses, so a
        // typo activates nothing (and no sequence number burns).
        let in_widgets = self
            .panel_surfaces
            .widget_any_owner(panel_id)
            .is_some_and(|surface| surface.rows.contains_key(&element));
        let in_scene = self
            .panel_surfaces
            .scene_any_owner(panel_id)
            .is_some_and(|scene| {
                scene
                    .elements
                    .iter()
                    .any(|node| node.stable_id() == element)
            });
        let requested = req["kind"].as_str().map(|kind| kind.to_ascii_lowercase());
        let requested = requested.as_deref();
        let kind = match requested {
            Some("node_activated") => {
                if !in_widgets {
                    return err(format!(
                        "plugin_panel_action: panel {panel_id} has no widget row {raw_element}"
                    ));
                }
                "node_activated"
            }
            Some("element_clicked") => {
                if !in_scene {
                    return err(format!(
                        "plugin_panel_action: panel {panel_id} has no scene element {raw_element}"
                    ));
                }
                "element_clicked"
            }
            Some(other) => {
                return err(format!(
                    "plugin_panel_action: unknown kind {other} (node_activated | element_clicked)"
                ));
            }
            None => {
                if in_widgets {
                    "node_activated"
                } else if in_scene {
                    "element_clicked"
                } else {
                    return err(format!(
                        "plugin_panel_action: panel {panel_id} has no surface element {raw_element}"
                    ));
                }
            }
        };
        let routed = if kind == "node_activated" {
            self.panel_event_router.on_node_activated(panel_id, element)
        } else {
            self.panel_event_router
                .on_element_clicked(panel_id, element)
        };
        let sequence = routed.sequence;
        #[cfg(not(target_arch = "wasm32"))]
        crate::plugin::v4_support::publish_surface_event_to_plugin(
            owner,
            routed.panel_id,
            routed.sequence,
            routed.event,
        );
        #[cfg(target_arch = "wasm32")]
        let _ = (owner, routed);
        json!({
            "ok": true,
            "panel_id": panel_id,
            "element": raw_element,
            "kind": kind,
            "sequence": sequence,
            "delivery": "best_effort_owner_targeted",
        })
    }

    /// Run a command line headlessly. Thin wrapper over the shared
    /// [`OpenCADStudio::run_one_command_line`] (see `cmd_result.rs`), which the
    /// GUI command line shares so both process `UCS Z 90` / `LINE 0,0 10,10` /
    /// `PDMODE 3` identically. A caller sends one command per call, so words
    /// the command did not ask for stay unconsumed rather than starting the
    /// next command.
    fn run_headless(&mut self, cmd: &str) -> Result<(), String> {
        let task = self.run_one_command_line(cmd);
        self.drive_headless_task(task)
    }

    pub(super) fn drive_headless_task(
        &mut self,
        task: iced::Task<super::Message>,
    ) -> Result<(), String> {
        // Driven here to the end, a plugin command cannot wait for the
        // window to draw: nothing in it defers, and one the line that made
        // `task` already deferred goes on at once (#3650).
        let pass = std::mem::replace(&mut self.plugins.plugin_frame_pass, true);
        self.on_plugin_frame_drawn();
        #[cfg(not(target_arch = "wasm32"))]
        let task = iced::Task::batch([task, self.take_plugin_embed_picture_tasks()]);
        let driven = self.drive_headless_task_to_end(task);
        self.plugins.plugin_frame_pass = pass;
        driven
    }

    fn drive_headless_task_to_end(
        &mut self,
        task: iced::Task<super::Message>,
    ) -> Result<(), String> {
        use iced::futures::StreamExt;
        let mut streams = Vec::new();
        let mut refused = None;
        if let Some(stream) = iced_runtime::task::into_stream(task) {
            streams.push(stream);
        }
        while let Some(stream) = streams.last_mut() {
            match iced::futures::executor::block_on(stream.next()) {
                Some(iced_runtime::Action::Output(message)) => {
                    let next = self.update(message);
                    if let Some(stream) = iced_runtime::task::into_stream(next) {
                        streams.push(stream);
                    }
                }
                Some(iced_runtime::Action::Widget(_))
                | Some(iced_runtime::Action::Tick)
                | Some(iced_runtime::Action::Reload)
                // Raising a window is for the person at the screen.
                | Some(iced_runtime::Action::Window(
                    iced_runtime::window::Action::GainFocus(_)
                    | iced_runtime::window::Action::RequestUserAttention(..),
                )) => {}
                // The rest still runs: a request settles in its last message,
                // and one that never settled kept the session busy.
                Some(action) => {
                    refused
                        .get_or_insert_with(|| format!("GUI runtime required for {action:?}"));
                }
                None => {
                    streams.pop();
                }
            }
        }
        self.finish_all_pending_history();
        // The command that asked for a file ended as if it was cancelled.
        if crate::sys::take_file_dialog_refused() {
            self.command_line.push_error(
                "This session has no window to pick a file in: give the command a file path.",
            );
        }
        refused.map_or(Ok(()), Err)
    }

    /// The first message that `task` gives, not yet given to `update`: a
    /// test can change what a worker's result meets before it arrives.
    #[cfg(test)]
    pub(in crate::app) fn first_task_message(task: iced::Task<super::Message>) -> super::Message {
        use iced::futures::StreamExt;
        let mut stream = iced_runtime::task::into_stream(task).expect("a task");
        loop {
            match iced::futures::executor::block_on(stream.next()) {
                Some(iced_runtime::Action::Output(message)) => return message,
                Some(_) => {}
                None => panic!("the task ended without a message"),
            }
        }
    }

    /// Query entities by identity, metadata and exact plane-curve relationships.
    pub(super) fn entity_query(&self, i: usize, req: &Value) -> Value {
        let tab = &self.tabs[i];
        if let Some(pair) = req["intersections"].as_array() {
            if pair.len() != 2 {
                return err("query intersections expects exactly two handles");
            }
            let Some(first) = request_handle(&pair[0]) else {
                return err("query intersections contains an invalid first handle");
            };
            let Some(second) = request_handle(&pair[1]) else {
                return err("query intersections contains an invalid second handle");
            };
            let Some(first_entity) = tab.scene.session.document.get_entity(first) else {
                return err("query intersections first entity does not exist");
            };
            let Some(second_entity) = tab.scene.session.document.get_entity(second) else {
                return err("query intersections second entity does not exist");
            };
            let Some(first_curve) = plan_curve(first_entity) else {
                return err("query intersections first entity is not a planar curve");
            };
            let Some(second_curve) = plan_curve(second_entity) else {
                return err("query intersections second entity is not a planar curve");
            };
            let crossings = ocs_geom::geom2d::intersect(
                &first_curve,
                &second_curve,
                ocs_geom::geom2d::Tolerance::default(),
            );
            return json!({
                "ok":true,
                "document_id":tab.id,
                "geometry_revision":tab.scene.epochs.geometry_epoch,
                "handles":[format!("{:X}",first.value()),format!("{:X}",second.value())],
                "count":crossings.len(),
                "intersections":crossings.into_iter().map(|crossing|json!({
                    "point":[crossing.point[0],crossing.point[1]],
                    "parameter_first":crossing.t_a,
                    "parameter_second":crossing.t_b,
                    "z_first":line_height_at(first_entity, crossing.point),
                    "z_second":line_height_at(second_entity, crossing.point)
                })).collect::<Vec<_>>()
            });
        }

        let type_filter = req["type"].as_str();
        let layer_filter = req["layer"].as_str();
        let layer_prefix_lower: Option<String> = req
            .get("layer_prefix")
            .and_then(Value::as_str)
            .map(str::trim)
            .map(|s| s.trim_end_matches('*'))
            .filter(|s| !s.is_empty())
            .map(str::to_ascii_lowercase);
        let layers_filter: Option<Vec<&str>> = req
            .get("layers")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
            })
            .filter(|v| !v.is_empty());
        let xdata_filter = req["xdata_app"].as_str();
        let handles: Option<std::collections::HashSet<u64>> = req["handles"]
            .as_array()
            .map(|values| {
                values
                    .iter()
                    .filter_map(request_handle)
                    .map(|h| h.value())
                    .collect()
            })
            .or_else(|| {
                request_handle(&req["handle"])
                    .map(|handle| std::iter::once(handle.value()).collect())
            });
        let near = request_point(req, "near");
        let contains = request_point(req, "contains_point");
        let bounds = req["bounds"].as_array().and_then(|values| {
            (values.len() == 4)
                .then(|| {
                    Some([
                        values[0].as_f64()?,
                        values[1].as_f64()?,
                        values[2].as_f64()?,
                        values[3].as_f64()?,
                    ])
                })
                .flatten()
        });
        if req.get("handles").is_some()
            && handles
                .as_ref()
                .is_some_and(|parsed| parsed.len() != req["handles"].as_array().map_or(0, Vec::len))
        {
            return err("query handles contains an invalid hexadecimal handle");
        }
        if req.get("handle").is_some() && request_handle(&req["handle"]).is_none() {
            return err("query handle must be hexadecimal");
        }
        if req.get("near").is_some() && near.is_none() {
            return err("query near expects two or three finite coordinates");
        }
        if req.get("contains_point").is_some() && contains.is_none() {
            return err("query contains_point expects two or three finite coordinates");
        }
        if req.get("bounds").is_some()
            && bounds.is_none_or(|bounds| {
                !bounds.iter().all(|value| value.is_finite())
                    || bounds[0] > bounds[2]
                    || bounds[1] > bounds[3]
            })
        {
            return err("query bounds expects finite [min_x,min_y,max_x,max_y]");
        }
        let detail = req["detail"].as_str().unwrap_or("geometry");
        if !matches!(detail, "summary" | "geometry" | "full") {
            return err("query detail must be summary, geometry or full");
        }
        let limit = req["limit"].as_u64().unwrap_or(1000).min(10000) as usize;
        let offset = req["offset"].as_u64().unwrap_or(0) as usize;

        const WHERE_OPS: &[&str] = &[
            "eq",
            "ne",
            "lt",
            "lte",
            "gt",
            "gte",
            "contains",
            "starts_with",
            "ends_with",
            "in",
            "exists",
            "not_exists",
        ];
        if let Some(filters) = req["where"].as_array() {
            for filter in filters {
                let path_ok = filter["path"]
                    .as_str()
                    .is_some_and(|path| path.is_empty() || path.starts_with('/'));
                let op_ok = filter["op"].as_str().unwrap_or("eq");
                if !path_ok || !WHERE_OPS.contains(&op_ok) {
                    return err(format!(
                        "where filters need a JSON Pointer path and one op: {}",
                        WHERE_OPS.join(", ")
                    ));
                }
            }
        }

        let layout_target = match crate::app::control::sheets::optional_layout_target(&tab.scene, req)
        {
            Ok(target) => target,
            Err(error) => {
                let msg = error["error"]
                    .as_str()
                    .unwrap_or("invalid layout")
                    .to_string();
                return err(msg);
            }
        };

        let space_names: rustc_hash::FxHashMap<document::Handle, String> = tab
            .scene
            .session.document
            .block_records
            .iter()
            .map(|record| (record.handle, record.name.clone()))
            .collect();
        let to_json = |e: &document::EntityType| {
            let mut record = entity_json(
                &tab.scene.session.document,
                e,
                detail,
                crate::plugin::entity_labels::custom_entity_class_label(
                    &self.plugin_ui.disabled_plugins,
                    e,
                ),
            );
            if let Some(obj) = record.as_object_mut() {
                obj.insert(
                    "space".into(),
                    space_names
                        .get(&e.common().owner_handle)
                        .map_or(Value::Null, |name| json!(name.clone())),
                );
            }
            record
        };
        let mut matched = Vec::new();
        for e in tab.scene.session.document.entities() {
            if let Some((_, block_handle)) = &layout_target {
                if e.common().owner_handle != *block_handle {
                    continue;
                }
            }
            if handles
                .as_ref()
                .is_some_and(|handles| !handles.contains(&e.common().handle.value()))
            {
                continue;
            }
            if type_filter.is_some_and(|value| !entity_type_matches(e, value))
                || layer_filter.is_some_and(|pattern| {
                    !crate::io::xref_model::wildcard_match(&e.common().layer, pattern)
                })
                || layer_prefix_lower
                    .as_deref()
                    .is_some_and(|pfx| !e.common().layer.to_ascii_lowercase().starts_with(pfx))
                || layers_filter.as_ref().is_some_and(|patterns| {
                    !patterns
                        .iter()
                        .any(|pat| crate::io::xref_model::wildcard_match(&e.common().layer, pat))
                })
                || xdata_filter
                    .is_some_and(|app| e.common().extended_data.get_record(app).is_none())
            {
                continue;
            }
            let entity = req["where"].as_array().map(|_| to_json(e));
            if let Some(filters) = req["where"].as_array() {
                // Resolve against the record at the requested detail first,
                // then raw properties for legacy paths such as /common/layer.
                let properties = serde_json::to_value(e).ok().and_then(|wrapper| {
                    wrapper
                        .as_object()
                        .and_then(|object| object.values().next().cloned())
                });
                let mut matches = true;
                for filter in filters {
                    let path = filter["path"].as_str().unwrap_or("");
                    let actual = if path.is_empty() {
                        properties.as_ref()
                    } else {
                        entity
                            .as_ref()
                            .and_then(|record| record.pointer(path))
                            .or_else(|| {
                                properties
                                    .as_ref()
                                    .and_then(|properties| properties.pointer(path))
                            })
                    };
                    match crate::app::record_api::compare(
                        actual,
                        filter["op"].as_str().unwrap_or("eq"),
                        filter.get("value"),
                    ) {
                        Ok(true) => {}
                        Ok(false) => {
                            matches = false;
                            break;
                        }
                        Err(error) => return err(format!("where filter: {error}")),
                    }
                }
                if !matches {
                    continue;
                }
            }
            if let Some(bounds) = bounds {
                let (min, max) =
                    crate::scene::convert::tess::entity_bounds_in(&tab.scene.session.document, e);
                if max[0] < bounds[0]
                    || max[1] < bounds[1]
                    || min[0] > bounds[2]
                    || min[1] > bounds[3]
                {
                    continue;
                }
            }
            let curve = (near.is_some() || contains.is_some())
                .then(|| crate::entities::curve::entity_curve_xy(e))
                .flatten();
            if let Some(point) = contains {
                let Some(curve) = curve.as_ref().filter(|curve| curve.is_closed()) else {
                    continue;
                };
                if !ocs_geom::geom2d::contains(
                    std::slice::from_ref(curve),
                    point,
                    ocs_geom::geom2d::Tolerance::default(),
                ) {
                    continue;
                }
            }
            let nearest = near.and_then(|point| {
                curve
                    .as_ref()
                    .map(|curve| ocs_geom::geom2d::closest_point(curve, point))
            });
            if near.is_some() && nearest.is_none() {
                continue;
            }
            matched.push(Matched {
                entity: e,
                record: entity,
                nearest,
            });
        }
        if near.is_some() {
            matched.sort_by(|left, right| match (&left.nearest, &right.nearest) {
                (Some(left), Some(right)) => left.distance.total_cmp(&right.distance),
                (left, right) => left.is_some().cmp(&right.is_some()),
            });
        }
        let finished = |matched: Matched<'_>| {
            let Matched {
                entity: e,
                record,
                nearest,
            } = matched;
            let mut entity = record.unwrap_or_else(|| to_json(e));
            let object = entity.as_object_mut().expect("entity JSON object");
            if detail != "summary" {
                object.insert(
                    "constraints".into(),
                    constraint_records_json(&tab.scene, e.common().handle),
                );
            }
            if let Some(nearest) = nearest {
                object.insert("distance".into(), json!(nearest.distance));
                object.insert(
                    "closest_point".into(),
                    json!([nearest.point[0], nearest.point[1]]),
                );
                object.insert("parameter".into(), json!(nearest.t));
            }
            entity
        };
        // Every match counts, but only the page is built.
        let count = matched.len();
        let after_page = matched.split_off(offset.saturating_add(limit).min(count));
        let page = matched.split_off(offset.min(matched.len()));
        let page: Vec<Value> = page.into_iter().map(finished).collect();
        let fields = req["fields"].as_array();
        // A field the matched entities do not carry used to be dropped without a
        // word: the record came back as its handle alone, which reads as "this
        // entity has no such value" rather than "the parameter was not applied".
        if let Some(requested) = fields {
            let mut unknown: Vec<&str> = requested
                .iter()
                .filter_map(Value::as_str)
                .filter(|name| *name != "handle")
                .collect();
            for entity in &page {
                unknown.retain(|name| entity.get(name).is_none());
            }
            // A match outside the page can still carry a field.
            for other in matched.into_iter().chain(after_page) {
                if unknown.is_empty() {
                    break;
                }
                let entity = finished(other);
                unknown.retain(|name| entity.get(name).is_none());
            }
            if !unknown.is_empty() {
                return err(format!(
                    "query: no matched entity has the field(s): {}",
                    unknown.join(", ")
                ));
            }
        }
        let entities: Vec<Value> = page
            .into_iter()
            .map(|entity| projected_fields(entity, fields))
            .collect();
        json!({
            "ok": true,
            "document_id":tab.id,
            "geometry_revision":tab.scene.epochs.geometry_epoch,
            "count": count,
            "returned": entities.len(),
            "next_offset": (offset + entities.len() < count).then_some(offset + entities.len()),
            "entities": entities,
        })
    }

    /// Pre-delivery check of the active document against an intended output
    /// format and version: dangling layers/blocks, duplicate handles,
    /// non-finite bounds, lossy records and the source DXF handle graph.
    fn document_audit(&self, req: &Value) -> Value {
        let i = self.active_tab;
        let tab = &self.tabs[i];
        let document = &tab.scene.session.document;
        let source_is_dxf = crate::io::source_is_dxf(tab.current_path.as_deref(), document);
        let path = req["path"]
            .as_str()
            .map(std::path::Path::new)
            .or(tab.current_path.as_deref());
        let (target_version, target_is_dxf) =
            match requested_save_target(req, document.version, source_is_dxf, path) {
                Ok(target) => target,
                Err(error) => return err(format!("audit: {error}")),
            };

        let declared_layers: HashSet<String> = document
            .layers
            .iter()
            .map(|layer| layer.name.to_ascii_uppercase())
            .collect();
        let block_names: HashSet<String> = document
            .block_records
            .iter()
            .map(|block| block.name.to_ascii_uppercase())
            .collect();
        let mut missing_layers = std::collections::BTreeSet::new();
        let mut missing_blocks = std::collections::BTreeSet::new();
        let mut duplicate_handles = std::collections::BTreeSet::new();
        let mut seen_handles = HashSet::new();
        let mut serialization_errors = Vec::new();
        let mut non_finite_bounds = Vec::new();
        let mut unknown_entities = 0usize;
        let mut bounds: Option<([f64; 3], [f64; 3])> = None;

        for entity in document.entities() {
            let common = entity.common();
            if !declared_layers.contains(&common.layer.to_ascii_uppercase()) {
                missing_layers.insert(common.layer.clone());
            }
            if !seen_handles.insert(common.handle.value()) {
                duplicate_handles.insert(format!("{:X}", common.handle.value()));
            }
            if let document::EntityType::Insert(insert) = entity {
                if !block_names.contains(&insert.block_name.to_ascii_uppercase()) {
                    missing_blocks.insert(insert.block_name.clone());
                }
            }
            if matches!(entity, document::EntityType::Unknown(_)) {
                unknown_entities += 1;
            }
            if let Err(error) = serde_json::to_value(entity) {
                serialization_errors.push(format!("{:X}: {error}", common.handle.value()));
            }
            let (min, max) = crate::scene::convert::tess::entity_bounds(entity);
            if min.into_iter().chain(max).any(|value| !value.is_finite()) {
                non_finite_bounds.push(format!("{:X}", common.handle.value()));
            } else {
                bounds = Some(match bounds {
                    None => (min, max),
                    Some((mut all_min, mut all_max)) => {
                        for axis in 0..3 {
                            all_min[axis] = all_min[axis].min(min[axis]);
                            all_max[axis] = all_max[axis].max(max[axis]);
                        }
                        (all_min, all_max)
                    }
                });
            }
        }
        for (handle, object) in &document.objects {
            if let Err(error) = serde_json::to_value(object) {
                serialization_errors.push(format!("object {:X}: {error}", handle.value()));
            }
        }

        let losses = SaveLosses::of(document, target_version, target_is_dxf);
        let dropped = losses.dropped;
        let mut issues = Vec::new();
        if !missing_layers.is_empty() {
            issues.push(
                json!({"severity":"error","code":"undeclared_layer","values":missing_layers}),
            );
        }
        if !missing_blocks.is_empty() {
            issues.push(json!({"severity":"error","code":"missing_block","values":missing_blocks}));
        }
        if !duplicate_handles.is_empty() {
            issues.push(json!({"severity":"error","code":"duplicate_entity_handle","values":duplicate_handles}));
        }
        if !serialization_errors.is_empty() {
            issues.push(json!({"severity":"error","code":"non_serializable_record","values":serialization_errors}));
        }
        if !non_finite_bounds.is_empty() {
            issues.push(
                json!({"severity":"error","code":"non_finite_bounds","handles":non_finite_bounds}),
            );
        }
        if dropped > 0 {
            issues.push(json!({
                "severity":"warning",
                "code":"lossy_conversion",
                "message":format!("{dropped} unsupported record(s) would be dropped"),
                "records":losses.records_json(),
            }));
        }
        #[cfg(not(target_arch = "wasm32"))]
        let source_dxf_structure = if source_is_dxf {
            tab.current_path
                .as_deref()
                .filter(|path| path.is_file())
                .and_then(|path| audit_ascii_dxf_references(path).ok())
        } else {
            None
        };
        #[cfg(target_arch = "wasm32")]
        let source_dxf_structure: Option<Value> = None;
        if source_dxf_structure
            .as_ref()
            .is_some_and(|audit| audit["ok"] != true)
        {
            issues.push(json!({
                "severity":"error","code":"invalid_dxf_handle_graph",
                "details":source_dxf_structure.clone(),
            }));
        }
        let errors = issues
            .iter()
            .filter(|issue| issue["severity"] == "error")
            .count();
        let warnings = issues
            .iter()
            .filter(|issue| issue["severity"] == "warning")
            .count();
        #[cfg(not(target_arch = "wasm32"))]
        let source_sha256 = tab
            .current_path
            .as_deref()
            .filter(|path| path.is_file())
            .and_then(|path| sha256_file(path).ok());
        #[cfg(target_arch = "wasm32")]
        let source_sha256: Option<String> = None;
        json!({
            "ok": errors == 0,
            "status": if errors > 0 { "failed" } else if warnings > 0 { "warning" } else { "passed" },
            "document_id": tab.id,
            "source": {
                "path": tab.current_path,
                "format": source_format(tab.current_path.as_deref(), source_is_dxf),
                "version": format!("{:?}", document.version),
                "sha256": source_sha256,
                "dxf_structure": source_dxf_structure,
            },
            "target": {
                "format": if target_is_dxf { "dxf" } else { "dwg" },
                "version": format!("{target_version:?}"),
                "dropped_on_save": dropped,
                "dropped_records": losses.records_json(),
                "mtext_losses": losses.mtext_json(),
                "lossless": losses.lossless(),
            },
            "manifest": document_manifest(document),
            "bounds": bounds.map(|(min,max)| json!({"min":min,"max":max})),
            "unknown_entities": unknown_entities,
            "issues": issues,
            "summary": {"errors":errors,"warnings":warnings},
        })
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn save_verified_request(&mut self, req: &Value) -> Result<Value, Value> {
        let i = self.active_tab;
        if self.tabs[i].block_test.is_some() {
            return Err(
                json!({"ok":false,"code":"temporary_document","error":"Test Block is temporary and cannot be saved."}),
            );
        }
        if self.tabs[i]
            .ifccad_session
            .as_ref()
            .is_some_and(ocs_save::IfccadSession::has_native_context)
        {
            return Err(json!({
                "ok": false, "status": "failed", "code": "unsupported_format",
                "error": "This drawing has retained IFCCAD content. Use Save as .ifccad.",
            }));
        }
        let Some(raw_path) = req["path"].as_str() else {
            return Err(
                json!({"ok":false,"status":"failed","code":"path_required","error":"save_verified requires an explicit absolute path"}),
            );
        };
        let path = std::path::PathBuf::from(raw_path);
        if !path.is_absolute() {
            return Err(
                json!({"ok":false,"status":"failed","code":"absolute_path_required","error":"save_verified path must be absolute"}),
            );
        }
        let extension = path
            .extension()
            .and_then(|value| value.to_str())
            .map(str::to_ascii_lowercase);
        if !matches!(extension.as_deref(), Some("dwg" | "dxf")) {
            return Err(
                json!({"ok":false,"status":"failed","code":"unsupported_format","error":"save_verified path must end in .dwg or .dxf"}),
            );
        }
        if path.exists() && req["overwrite"].as_bool() != Some(true) {
            return Err(
                json!({"ok":false,"status":"failed","code":"destination_exists","error":"destination exists; set overwrite=true to replace it"}),
            );
        }
        let document = &self.tabs[i].scene.session.document;
        let source_is_dxf =
            crate::io::source_is_dxf(self.tabs[i].current_path.as_deref(), document);
        let (version, is_dxf) =
            requested_save_target(req, document.version, source_is_dxf, Some(&path)).map_err(
                |error| json!({"ok":false,"status":"failed","code":"invalid_target","error":error}),
            )?;
        let audit = self.document_audit(req);
        if audit["summary"]["errors"].as_u64().unwrap_or(0) > 0 {
            return Err(json!({
                "ok":false,"status":"failed","code":"audit_failed",
                "error":"pre-save structural audit failed","audit":audit,
            }));
        }
        let losses = SaveLosses::of(document, version, is_dxf);
        let dropped = losses.dropped;
        if !losses.lossless() && req["allow_lossy"].as_bool() != Some(true) {
            return Err(json!({
                "ok":false,"status":"failed","code":"lossy_conversion_not_acknowledged",
                "error":losses.refusal(),
                "dropped_on_save":dropped,
                "dropped_records":losses.records_json(),
                "mtext_losses":losses.mtext_json(),
            }));
        }

        self.prepare_native_save(i);
        // The same snapshot a normal save writes: display-only overrides and
        // resolved xref content stay out of the file.
        let snapshot = self.tabs[i].document_for_save();
        // Bake simulation: save_as_version mints *D geometry blocks on its
        // private clone, so the reopened manifest always contains baked
        // sub-entities. Compare against the same baked view or every new
        // (still blockless) dimension trips a false semantic_mismatch.
        let mut baked_view = snapshot.clone();
        crate::modules::draw::modify::explode::bake_dimension_blocks(&mut baked_view);
        if is_dxf {
            ocs_save::prune_omitted_dxf_records(&mut baked_view);
        }
        let before = document_manifest(&baked_view);
        crate::io::save_as_version(&snapshot, &path, version).map_err(|error| {
            json!({
                "ok":false,"status":"failed","code":"save_failed","error":error,
            })
        })?;
        self.tabs[i].scene.note_tables_saved();
        // The bytes are now ours even if a later hash/audit/reopen check fails.
        // Refresh the guard immediately so a diagnostic failure cannot make the
        // next ordinary save look like an external edit of the same path.
        if self.tabs[i]
            .current_path
            .as_deref()
            .is_some_and(|current| super::update::native_paths_match(current, &path))
        {
            self.refresh_native_edit_guard_after_save(i, &path, false, None);
        }
        let sha256 = sha256_file(&path).map_err(|error| {
            json!({
                "ok":false,"status":"failed","code":"hash_failed","error":error,
                "saved":path,
            })
        })?;
        let dxf_structure = if is_dxf {
            Some(audit_ascii_dxf_references(&path).map_err(|error| {
                json!({
                    "ok":false,"status":"failed","code":"dxf_audit_failed","error":error,
                    "saved":path,"sha256":sha256,
                })
            })?)
        } else {
            None
        };
        if dxf_structure
            .as_ref()
            .is_some_and(|audit| audit["ok"] != true)
        {
            return Err(json!({
                "ok":false,"status":"failed","code":"invalid_dxf_handle_graph",
                "error":"saved DXF contains duplicate or dangling handle references; file was preserved for diagnosis",
                "saved":path,"sha256":sha256,"dxf_structure":dxf_structure,
                "target_version":format!("{version:?}"),
            }));
        }
        let reopened = crate::io::load_file(&path).map_err(|error| {
            json!({
                "ok":false,"status":"failed","code":"reopen_failed","error":error,
                "saved":path,"sha256":sha256,
            })
        })?;
        if reopened.version != version {
            return Err(json!({
                "ok":false,"status":"failed","code":"version_mismatch",
                "error":"saved drawing reopened with a different CAD version",
                "saved":path,"sha256":sha256,"requested":format!("{version:?}"),
                "actual":format!("{:?}",reopened.version),"dxf_structure":dxf_structure,
            }));
        }
        let after = document_manifest(&reopened);
        if before != after {
            return Err(json!({
                "ok":false,"status":"failed","code":"semantic_mismatch",
                "error":"saved drawing reopened but its entity manifest changed; file was preserved for diagnosis",
                "saved":path,"sha256":sha256,"before":before,"after":after,
                "target_format":if is_dxf { "dxf" } else { "dwg" },
                "target_version":format!("{version:?}"),"dropped_on_save":dropped,
            }));
        }
        Ok(json!({
            "ok":true,"status":"completed","verified":true,
            "saved":path,"sha256":sha256,"bytes":std::fs::metadata(&path).map(|m|m.len()).unwrap_or(0),
            "target_format":if is_dxf { "dxf" } else { "dwg" },
            "target_version":format!("{version:?}"),"dropped_on_save":dropped,
            "dropped_records":losses.records_json(),
            "mtext_losses":losses.mtext_json(),
            "manifest":after,"audit":audit,"dxf_structure":dxf_structure,
        }))
    }

    /// Count of entities in the active document, total and by type.
    fn entity_summary(&self) -> Value {
        let i = self.active_tab;
        let mut by_type: std::collections::BTreeMap<String, u64> = Default::default();
        let mut total = 0u64;
        for e in self.tabs[i].scene.session.document.entities() {
            *by_type
                .entry(crate::entities::names::ui_name(e).to_string())
                .or_default() += 1;
            total += 1;
        }
        json!({ "ok": true, "total": total, "by_type": by_type })
    }
}

#[cfg(test)]
mod tests {
    use crate::ui::messages::FileOpenMsg;
    use crate::ui::messages::SnapMsg;
    use crate::ui::messages::ViewportMsg;
    use crate::ui::messages::RecoveryMsg;
    use crate::ui::messages::LayoutMsg;
    use crate::ui::ribbon::RibbonMsg;
    #[test]
    fn opening_a_dxf_draws_at_its_saved_annotation_scale() {
        let mut document = document::Document::new();
        let scale = document::objects::Scale::new("1:100", 1.0, 100.0);
        crate::scene::annotative::ensure_scale_object(&mut document, &scale);
        document.header.current_annotation_scale = "1:100".to_string();
        let bytes =
            crate::io::save_to_bytes(&document, "dxf", document::DxfVersion::AC1027).expect("save");
        let path = std::env::temp_dir().join(format!(
            "ocs_saved_annotation_scale_{}.dxf",
            std::process::id()
        ));
        std::fs::write(&path, bytes).expect("write");

        let mut app = OpenCADStudio::new_for_test();
        let request = serde_json::json!({"op": "open", "path": path}).to_string();
        let opened = app.automation_op(&request);
        let _ = std::fs::remove_file(&path);
        assert_eq!(opened["ok"], true, "{opened}");

        let scene = &app.tabs[app.active_tab].scene;
        assert_eq!(scene.session.document.header.current_annotation_scale, "1:100");
        assert!((scene.display_settings.annotation_scale - 100.0).abs() < 1e-3);
    }

    #[test]
    fn ifc_xref_timestamps_belong_to_one_automation_drawing() {
        let mut app = super::OpenCADStudio::new_for_test();
        let path = std::env::temp_dir().join(format!(
            "ocs_xref_drawing_swap_{}.dxf",
            std::process::id()
        ));
        let bytes = crate::io::save_to_bytes(
            &document::Document::new(),
            "dxf",
            document::DxfVersion::AC1027,
        )
        .expect("save");
        std::fs::write(&path, bytes).expect("write");
        for request in [
            serde_json::json!({"op": "new"}),
            serde_json::json!({"op": "open", "path": path}),
        ] {
            let i = app.active_tab;
            app.tabs[i].xref_stat_cache.insert(0x176f, std::time::SystemTime::now());
            let result = app.automation_op(&request.to_string());
            assert_eq!(result["ok"], true, "{result}");
            assert!(app.tabs[i].xref_stat_cache.0.is_empty());
        }
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn clayer_command_sets_layer_used_by_new_geometry() {
        let mut app = super::OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        app.automation_op(r#"{"op":"run","cmd":"LAYER NEW Annotations"}"#);
        app.automation_op(r#"{"op":"run","cmd":"CLAYER Annotations"}"#);
        app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,0"}"#);
        let lines = app.automation_op(r#"{"op":"query","type":"Line"}"#);
        assert_eq!(lines["entities"][0]["layer"], "Annotations");
    }
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn built_in_edits_advance_plugin_document_fingerprint_once() {
        let mut app = super::OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let before = app.plugin_ui.last_plugin_document.expect("new drawing published");
        app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,0"}"#);
        let after = app.plugin_ui.last_plugin_document.expect("line edit published");
        assert_eq!(after.0, app.tabs[app.active_tab].id);
        assert_ne!(after, before);
        assert_eq!(after.1, app.tabs[app.active_tab].scene.epochs.geometry_epoch);
        app.automation_op(r#"{"op":"query","type":"Line"}"#);
        assert_eq!(app.plugin_ui.last_plugin_document, Some(after));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn plugin_edit_publication_is_not_repeated_at_message_boundary() {
        use document::EntityType;
        use document::entities::Point;

        let mut app = super::OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let tab = app.active_tab;
        let mut host = super::super::plugin_host::HostSession::new(&mut app, tab);
        host.add_entity(EntityType::Point(Point::new()));
        let published = app.plugin_ui.last_plugin_document.expect("plugin write published");
        app.notify_plugins_document_changed();
        assert_eq!(app.plugin_ui.last_plugin_document, Some(published));
    }

    // ── Native-plugin notification dispatch (API v9) ─────────────────────
    //
    // The app-level tests observe the dispatch seam in
    // `plugin::v4_support`: one recorded entry stands for one broadcast to
    // every loaded native plugin, so counts here are counts per plugin. The
    // write-semantics rule under test: dispatch happens at the message
    // boundary — after the mutation settled, never mid-undo/mid-pick — so
    // handlers may write through the plugin host API, and the fingerprint
    // guards plus idempotent re-marks keep that loop finite.

    fn plugin_dispatch_log() -> Vec<String> {
        crate::plugin::v4_support::take_test_dispatch_log()
    }

    // ── Plugin-panel surface facade (api v29, S08) ───────────────────────
    //
    // The MCP facade must produce the SAME event the GUI gesture produces:
    // both routes run through the one PanelEventRouter and the one
    // owner-targeted delivery, and the recorded dispatch log proves it.

    fn register_widget_panel(app: &mut super::OpenCADStudio, panel_id: &str) {
        // The reaper keeps surfaces only for VISIBLE owners; an in-process
        // test sink makes "acme.widgetpack" visible without a process.
        crate::plugin::grip_points::install_in_process_sink("acme.widgetpack", |_host, _event| {
            ocs_plugin_api::host::CustomGripResponse::default()
        });
        let panel = ocs_plugin_api::dialog::PanelDef::new(panel_id, "Tree");
        let mut state = crate::ui::window::plugin_panel::PluginPanelState::from_def(panel);
        state.owner_plugin_id = Some("acme.widgetpack".into());
        app.plugin_panels.insert(panel_id.to_string(), state);
        let mut surface =
            ocs_plugin_api::widget::WidgetSurface::new(ocs_plugin_api::widget::WidgetRevision(1));
        surface.rows.insert(
            ocs_plugin_api::scene::StableId(7),
            ocs_plugin_api::widget::WidgetRow {
                label: "Run".to_owned(),
                children: ocs_plugin_api::widget::WidgetChildren::Leaf,
                action: Some("run".to_owned()),
            },
        );
        surface.roots = vec![ocs_plugin_api::scene::StableId(7)];
        app.panel_surfaces
            .publish_widget("acme.widgetpack", panel_id, surface)
            .expect("widget surface publishes");
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn mcp_panel_action_routes_the_same_event_as_the_gui_gesture() {
        let mut app = super::OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        register_widget_panel(&mut app, "acme:tree");

        // GUI path: the message the native widget renderer sends on
        // activation (button row = the user pressed the button). Drain the
        // log first: setup dispatches (new drawing etc.) must not count.
        let _ = plugin_dispatch_log();
        let _ = app.update(crate::app::Message::PluginPanel(crate::ui::window::plugin_panel::PluginPanelMsg::WidgetNodeActivated {
            owner: "acme.widgetpack".into(),
            panel: "acme:tree".into(),
            node: ocs_plugin_api::scene::StableId(7),
        }));
        let gui_log = plugin_dispatch_log();
        assert_eq!(
            gui_log.len(),
            1,
            "GUI activation dispatches exactly one event"
        );

        // MCP path: the SAME activation through the facade.
        let result = app.automation_op(
            r#"{"op":"plugin_panel_action","panel_id":"acme:tree","element":7,"kind":"node_activated"}"#,
        );
        assert_eq!(result["ok"], true, "facade result: {result}");
        let mcp_log = plugin_dispatch_log();
        assert_eq!(
            mcp_log.len(),
            1,
            "facade activation dispatches exactly one event"
        );

        // Equivalence: same panel + same event; the per-surface sequence
        // advanced by exactly one (identity is the sequence, not content).
        let gui = gui_log[0].clone();
        let mcp = mcp_log[0].clone();
        assert!(
            gui.starts_with("PanelSurfaceEvent(acme:tree, seq 1, "),
            "gui: {gui}"
        );
        assert!(
            mcp.starts_with("PanelSurfaceEvent(acme:tree, seq 2, "),
            "mcp: {mcp}"
        );
        let event_part = |entry: &str| {
            let (_seq, event) = entry
                .split_once(", seq ")
                .map(|(_, rest)| rest.split_once(", ").map_or((rest, ""), |parts| parts))
                .expect("seq split");
            event.to_string()
        };
        assert_eq!(
            event_part(&mcp),
            event_part(&gui),
            "identical event payloads"
        );
        assert_eq!(result["sequence"], 2);
        assert_eq!(result["kind"], "node_activated");
    }

    /// #5940: a client can wait until the plugins have drawn.
    #[test]
    fn plugin_wait_ends_when_no_plugin_asks_anything() {
        let mut app = super::OpenCADStudio::new_for_test();
        let waited = app.automation_op(r#"{"op":"plugin_wait","quiet_ms":0}"#);
        assert_eq!((&waited["ok"], &waited["settled"]), (&true.into(), &true.into()), "{waited}");
        let refused = app.automation_op(r#"{"op":"plugin_wait","timeout_ms":-1}"#);
        assert_eq!(refused["ok"], false, "{refused}");
    }

    /// API v47: the bridge lists the host's operation registry, the catalog a
    /// plugin reads with the op `ops.catalog@1` through the same registry,
    /// with the kind-catalog fingerprint (S03a).
    #[test]
    fn plugin_ops_lists_the_host_operation_catalog() {
        let mut app = super::OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let listed = app.automation_op(r#"{"op":"plugin_ops"}"#);
        assert_eq!(listed["ok"], true);
        let ops = listed["ops"].as_array().expect("ops is a list");
        let ids: Vec<&str> = ops.iter().filter_map(|op| op["op_id"].as_str()).collect();
        assert_eq!(
            ids,
            vec![
                ocs_plugin_api::OP_CATALOG,
                ocs_plugin_api::ops::OP_DESCRIBE,
                ocs_plugin_api::ops::OP_GET,
                ocs_plugin_api::ops::OP_PAGE,
                ocs_plugin_api::ops::OP_RESOLVE,
                ocs_plugin_api::ops::OP_AGGREGATE,
                ocs_plugin_api::ops::OP_DEPENDENTS,
                // S03d: the kind listing joins the reads.
                ocs_plugin_api::ops::OP_LIST,
                // v82: the boundary of a solid.
                ocs_plugin_api::ops::OP_SOLID_BOUNDARY,
                // S05a: the create op joins the registry as its first
                // mutating entry.
                ocs_plugin_api::ops::OP_CREATE,
                // S05b: the change and delete ops follow it.
                ocs_plugin_api::ops::OP_UPDATE,
                ocs_plugin_api::ops::OP_DELETE,
                // S07: the plugin's own command read, then the S03d
                // read-grant control, then the S09 provisional preview ops
                // and the v89 graphics ops.
                ocs_plugin_api::ops::OP_COMMANDS,
                ocs_plugin_api::ops::OP_READ_GRANT,
                ocs_plugin_api::ops::OP_STAGE,
                ocs_plugin_api::ops::OP_STAGE_DISCARD,
                ocs_plugin_api::ops::OP_GRAPHICS_SET,
                ocs_plugin_api::ops::OP_GRAPHICS_CLEAR,
                // v90: the drawing in the contract's own types.
                ocs_plugin_api::drawing::OP_DRAWING_READ,
                ocs_plugin_api::drawing::OP_DRAWING_LAYERS,
                ocs_plugin_api::drawing::OP_DRAWING_WRITE,
                // v91: its records.
                ocs_plugin_api::drawing::OP_DRAWING_RECORDS,
                // v104: the last whole-object edits, and a plugin's word that
                // it is done.
                ocs_plugin_api::drawing::OP_DRAWING_EDITS,
                ocs_plugin_api::drawing::OP_DRAWING_DRAWN,
                // v112: what a plugin says of objects while the drawing is open.
                ocs_plugin_api::drawing::OP_DRAWING_MARKS,
            ]
        );
        assert_eq!(ops[0]["effect"], "Read");
        let listed_op = |id: &str| ops.iter().find(|op| op["op_id"] == id).expect("listed above");
        let delete = listed_op(ocs_plugin_api::ops::OP_DELETE);
        assert_eq!(delete["effect"], "Mutate");
        let commands = listed_op(ocs_plugin_api::ops::OP_COMMANDS);
        assert_eq!(commands["effect"], "Read");
        let grant = listed_op(ocs_plugin_api::ops::OP_READ_GRANT);
        assert_eq!(grant["effect"], "Control");
        assert_eq!(grant["max_rows_examined"], serde_json::Value::Null);
        let stage = listed_op(ocs_plugin_api::ops::OP_STAGE_DISCARD);
        assert_eq!(stage["effect"], "Stage");
        let stage = listed_op(ocs_plugin_api::ops::OP_STAGE);
        assert_eq!(stage["effect"], "Stage");
        assert_eq!(stage["max_rows_examined"], serde_json::Value::Null);
        assert_eq!(ops[0]["max_items"], ocs_plugin_api::MAX_OP_ITEMS as u64);
        assert!(listed["catalog_fingerprint"]
            .as_str()
            .is_some_and(|fingerprint| fingerprint.starts_with("fnv1a64-")));
        // The read-grant maxima the catalog advertises.
        assert_eq!(
            listed["read_grant"]["max_rows"],
            ocs_plugin_api::ops::READ_GRANT_MAX_ROWS
        );
        assert_eq!(
            listed["read_grant"]["max_bytes"],
            ocs_plugin_api::ops::READ_GRANT_MAX_BYTES
        );
        assert_eq!(
            listed["read_grant"]["max_window_ms"],
            ocs_plugin_api::ops::READ_GRANT_MAX_WINDOW_MS
        );
    }

    #[test]
    fn plugin_panels_overview_and_paged_rows_stay_bounded() {
        let mut app = super::OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        register_widget_panel(&mut app, "acme:tree");

        let overview = app.automation_op(r#"{"op":"plugin_panels"}"#);
        assert_eq!(overview["ok"], true);
        assert_eq!(overview["panels"][0]["panel_id"], "acme:tree");
        assert_eq!(overview["panels"][0]["owner"], "acme.widgetpack");
        assert_eq!(overview["panels"][0]["tiers"]["widgets"]["rows"], 1);

        let detail =
            app.automation_op(r#"{"op":"plugin_panels","panel_id":"acme:tree","tier":"widgets"}"#);
        assert_eq!(detail["ok"], true);
        assert_eq!(detail["rows"][0]["id"], 7);
        assert_eq!(detail["rows"][0]["action"], "run");
        assert_eq!(detail["rows"][0]["children"], "leaf");
        assert!(detail["next"].is_null(), "single row has no next cursor");

        // Unknown elements/panels refuse without dispatching any SURFACE
        // event (the automation wrapper's post-op document notifications
        // are the ordinary broadcast law, not the surface tier).
        let surface_events = |log: &[String]| {
            log.iter()
                .filter(|e| e.starts_with("PanelSurfaceEvent"))
                .count()
        };
        let before = surface_events(&plugin_dispatch_log());
        let missing = app
            .automation_op(r#"{"op":"plugin_panel_action","panel_id":"acme:tree","element":99}"#);
        assert_eq!(missing["ok"], false);
        let unknown = app
            .automation_op(r#"{"op":"plugin_panel_action","panel_id":"nobody:here","element":7}"#);
        assert_eq!(unknown["ok"], false);
        assert_eq!(
            surface_events(&plugin_dispatch_log()),
            before,
            "refusals dispatch no surface events"
        );
    }

    #[test]
    fn plugin_panels_pages_a_10k_row_surface_without_materializing_it() {
        let mut app = super::OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        // Same visibility law as the helper: an in-process test sink keeps
        // the owner's surface alive across the pump's reaper sweep.
        crate::plugin::grip_points::install_in_process_sink("acme.widgetpack", |_host, _event| {
            ocs_plugin_api::host::CustomGripResponse::default()
        });
        let panel = ocs_plugin_api::dialog::PanelDef::new("acme:big", "Big");
        let mut state = crate::ui::window::plugin_panel::PluginPanelState::from_def(panel);
        state.owner_plugin_id = Some("acme.widgetpack".into());
        app.plugin_panels.insert("acme:big".into(), state);
        let mut surface =
            ocs_plugin_api::widget::WidgetSurface::new(ocs_plugin_api::widget::WidgetRevision(1));
        for id in 1..=10_000u64 {
            surface.rows.insert(
                ocs_plugin_api::scene::StableId(id),
                ocs_plugin_api::widget::WidgetRow {
                    label: format!("row {id}"),
                    children: ocs_plugin_api::widget::WidgetChildren::Leaf,
                    action: None,
                },
            );
        }
        surface.roots = (1..=10_000u64)
            .map(ocs_plugin_api::scene::StableId)
            .collect();
        app.panel_surfaces
            .publish_widget("acme.widgetpack", "acme:big", surface)
            .expect("10k-row surface publishes (at the budget cap)");

        let detail = app.automation_op(
            r#"{"op":"plugin_panels","panel_id":"acme:big","tier":"widgets","rows":200}"#,
        );
        assert_eq!(detail["total_rows"], 10_000);
        assert_eq!(detail["rows"].as_array().map(Vec::len), Some(200));

        // Walk the cursor to the end: 50 pages of 200, ids strictly
        // increasing, every row seen exactly once.
        let mut seen = Vec::new();
        let mut after: Option<u64> = None;
        for _ in 0..1_000 {
            let mut request = json!({
                "op":"plugin_panels",
                "panel_id":"acme:big",
                "tier":"widgets",
                "rows":200,
            });
            if let Some(after) = after {
                request["after"] = json!(after);
            }
            let page = app.automation_op(&request.to_string());
            assert_eq!(page["ok"], true);
            let rows = page["rows"].as_array().cloned().unwrap_or_default();
            let empty = rows.is_empty();
            for row in &rows {
                seen.push(row["id"].as_u64().expect("row id"));
            }
            match page["next"]["after"].as_u64() {
                Some(next) => after = Some(next),
                None => break,
            }
            if empty {
                panic!("empty page with a next cursor");
            }
        }
        assert_eq!(seen.len(), 10_000, "every row paged exactly once");
        let mut sorted = seen.clone();
        sorted.sort_unstable();
        assert_eq!(sorted, seen, "pages are strictly increasing");
        assert_eq!(seen.first(), Some(&1));
        assert_eq!(seen.last(), Some(&10_000));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn an_edit_dispatches_document_changed_once_per_epoch() {
        use document::EntityType;
        use document::entities::Point;

        let mut app = super::OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let _ = plugin_dispatch_log();
        let tab = app.active_tab;

        let mut host = super::super::plugin_host::HostSession::new(&mut app, tab);
        host.add_entity(EntityType::Point(Point::new()));
        drop(host);
        app.notify_plugins_document_changed();

        let epoch = app.tabs[tab].scene.epochs.geometry_epoch;
        let log = plugin_dispatch_log();
        let changed: Vec<_> = log
            .iter()
            .filter(|entry| *entry == &format!("DocumentChanged({epoch})"))
            .collect();
        assert_eq!(
            changed.len(),
            1,
            "one settled edit dispatches exactly one DocumentChanged per plugin: {log:?}"
        );

        // The same epoch at the next boundary dispatches nothing further.
        app.notify_plugins_document_changed();
        let log = plugin_dispatch_log();
        assert!(
            log.iter()
                .all(|entry| *entry != format!("DocumentChanged({epoch})")),
            "the fingerprint guard suppresses duplicate dispatches: {log:?}"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_selection_change_dispatches_selection_changed() {
        let mut app = super::OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,0"}"#);
        let _ = plugin_dispatch_log();
        let i = app.active_tab;

        let handle = app.tabs[i]
            .scene
            .session.document
            .entities()
            .next()
            .expect("the drawn line")
            .common()
            .handle;
        let selection: rustc_hash::FxHashSet<document::Handle> = std::iter::once(handle).collect();
        app.tabs[i].scene.replace_selection(selection);
        app.notify_plugins_selection_changed();

        let log = plugin_dispatch_log();
        assert!(
            log.contains(&"SelectionChanged(1 handles)".to_string()),
            "a real selection change dispatches SelectionChanged: {log:?}"
        );

        // Unchanged selection at the next boundary: nothing further.
        app.notify_plugins_selection_changed();
        let log = plugin_dispatch_log();
        assert_eq!(log.len(), 0, "no duplicate dispatch: {log:?}");
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_document_open_dispatches_document_opened_once() {
        let mut app = super::OpenCADStudio::new_for_test();
        let _ = plugin_dispatch_log();

        app.automation_op(r#"{"op":"new"}"#);
        let tab_id = app.tabs[app.active_tab].id;
        let log = plugin_dispatch_log();
        let opened: Vec<_> = log
            .iter()
            .filter(|entry| **entry == format!("DocumentOpened({tab_id})"))
            .collect();
        assert_eq!(
            opened.len(),
            1,
            "a new document announces exactly one open: {log:?}"
        );

        // A follow-up op does not repeat it: the tab's pending flag cleared.
        app.automation_op(r#"{"op":"query","type":"Line"}"#);
        let log = plugin_dispatch_log();
        assert!(
            log.iter()
                .all(|entry| *entry != format!("DocumentOpened({tab_id})")),
            "no duplicate open dispatch: {log:?}"
        );
    }

    /// API v65: a tab switch is announced at the message boundary that notices
    /// it, once for the tab that came in front, and not again while it stays
    /// in front.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn switching_the_tab_announces_the_tab_in_front_once() {
        let mut app = super::OpenCADStudio::new_for_test();
        let _ = plugin_dispatch_log();
        // The first drawing opened is in front: the boundary announces it.
        app.automation_op(r#"{"op":"new"}"#);
        let tab = app.tabs[app.active_tab].id;
        let log = plugin_dispatch_log();
        assert!(
            log.contains(&format!("TabActivated({tab})")),
            "the tab in front is announced: {log:?}"
        );
        // Staying in front is no change.
        app.notify_plugins_document_changed();
        let log = plugin_dispatch_log();
        assert!(
            log.iter().all(|entry| !entry.starts_with("TabActivated")),
            "no second announcement of the same tab: {log:?}"
        );
        // Another drawing was in front (another tab of this kind of drawing
        // would carry the next id); the one before is in front again.
        app.plugin_ui.last_plugin_tab_in_front = Some(tab + 1);
        app.notify_plugins_document_changed();
        let log = plugin_dispatch_log();
        let announced: Vec<_> = log
            .iter()
            .filter(|entry| **entry == format!("TabActivated({tab})"))
            .collect();
        assert_eq!(announced.len(), 1, "the tab in front is announced again: {log:?}");
    }

    /// API v111: turning a layer off changes no object, so the plugins hear of
    /// it by itself, once.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_layer_turned_off_is_told_once() {
        let mut app = super::OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        app.notify_plugins_document_changed();
        let told = |app: &mut super::OpenCADStudio| {
            app.notify_plugins_document_changed();
            plugin_dispatch_log().iter().filter(|entry| entry.starts_with("LayersChanged")).count()
        };
        assert_eq!(told(&mut app), 0);
        for command in ["-LAYER N WALLS ", "-LAYER OFF WALLS ", "-LAYER F WALLS ", "-LAYER LO WALLS ", "UNDO 1", "LAYOUT S Layout1", "LAYOUT S Model"] {
            let task = app.run_command_line(command);
            app.drive_headless_task(task).unwrap();
            assert_eq!((told(&mut app), told(&mut app)), (1, 0), "{command}");
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_file_open_dispatches_document_opened_through_the_message_flow() {
        let mut app = super::OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let path =
            std::env::temp_dir().join(format!("ocs_opened_dispatch_{}.dxf", std::process::id(),));
        crate::io::save(&app.tabs[app.active_tab].scene.session.document, &path)
            .expect("save the open fixture");

        app.file_jobs.opening = Some(crate::app::OpenProgress {
            id: 7,
            name: "ocs_opened_dispatch.dxf".to_string(),
            source_path: Some(path.clone()),
            size_bytes: 0,
            state: std::sync::Arc::new(crate::io::OpenProgressState::new(
                crate::app::OPEN_PHASE_CACHING,
            )),
            started: std::time::Instant::now(),
            recovery_error: None,
            recovery_read_stats: None,
            fingerprint: None,
        });
        let bytes = std::fs::read(&path).expect("read the fixture back");
        let document = crate::io::load_bytes_finalized(&path, bytes).expect("reparse the fixture");
        let caches = crate::scene::build_derived_caches_with_progress(&document, &|_| {}, None);
        let _ = plugin_dispatch_log();
        let _ = app.update(crate::app::Message::DocumentFile(crate::ui::messages::DocumentFileMsg::FileOpened(
            7,
            Ok(Box::new((
                "ocs_opened_dispatch.dxf".to_string(),
                path.clone(),
                document,
                caches,
                None,
            ))),
        )));

        let tab_id = app.tabs[app.active_tab].id;
        let log = plugin_dispatch_log();
        let opened: Vec<_> = log
            .iter()
            .filter(|entry| **entry == format!("DocumentOpened({tab_id})"))
            .collect();
        assert_eq!(
            opened.len(),
            1,
            "the file-open message announces exactly one open: {log:?}"
        );
        // The next message boundary does not repeat it.
        app.notify_plugins_document_opened();
        let log = plugin_dispatch_log();
        assert_eq!(log.len(), 0, "the pending flag dedupes: {log:?}");
        let _ = std::fs::remove_file(&path);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn idempotent_designation_remarks_cannot_loop_the_dispatch() {
        use document::EntityType;
        use document::entities::Point;

        // Models the consumer plugin's re-mark handler: on DocumentChanged it
        // re-marks its entities through the plugin host API. The write goes
        // through, but because a re-mark of already-designated geometry is a
        // documented no-op — no epoch bump, no undo step, no publish — the
        // notification loop terminates instead of feeding itself.
        let mut app = super::OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let _ = plugin_dispatch_log();
        let tab = app.active_tab;

        let mut host = super::super::plugin_host::HostSession::new(&mut app, tab);
        let handle = host.add_entity(EntityType::Point(Point::new()));
        host.set_reference_only(handle, true).expect("mark");
        // The handler's "write": an idempotent re-mark after the notification.
        host.set_reference_only(handle, true)
            .expect("idempotent re-mark");
        drop(host);
        assert!(app.tabs[tab].scene.session.is_reference_only(handle));

        app.notify_plugins_document_changed();
        let epoch = app.tabs[tab].scene.epochs.geometry_epoch;
        let log = plugin_dispatch_log();
        let changed: Vec<_> = log
            .iter()
            .filter(|entry| **entry == format!("DocumentChanged({epoch})"))
            .collect();
        assert_eq!(
            changed.len(),
            1,
            "the designation write dispatched once, not one per re-mark: {log:?}"
        );

        // A further boundary run finds the same epoch: the loop has ended.
        app.notify_plugins_document_changed();
        let log = plugin_dispatch_log();
        assert_eq!(log.len(), 0, "idempotent re-marks emit nothing: {log:?}");
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn history_replay_emits_no_plugin_notifications_itself() {
        use document::EntityType;
        use document::entities::Point;

        // Undo/redo replay never publishes: the notification boundary is the
        // only channel, so replaying history steps in isolation is silent.
        let mut app = super::OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let _ = plugin_dispatch_log();
        let tab = app.active_tab;

        let mut host = super::super::plugin_host::HostSession::new(&mut app, tab);
        let handle = host.add_entity(EntityType::Point(Point::new()));
        host.set_reference_only(handle, true).expect("mark");
        drop(host);

        let _ = plugin_dispatch_log();
        app.undo_steps(1);
        assert!(
            !app.tabs[tab].scene.session.is_reference_only(handle),
            "undo reverted the designation"
        );
        let log = plugin_dispatch_log();
        assert_eq!(
            log.len(),
            0,
            "history replay itself emits no plugin notifications: {log:?}"
        );

        app.redo_steps(1);
        assert!(app.tabs[tab].scene.session.is_reference_only(handle));
        let log = plugin_dispatch_log();
        assert_eq!(log.len(), 0, "redo replay is equally silent: {log:?}");
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn dispatching_without_loaded_plugins_leaves_the_app_state_untouched() {
        // The default `on_notification` is a no-op; with no plugin processes
        // loaded, a full boundary pass must not disturb the host.
        let mut app = super::OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let epoch = app.tabs[i].scene.epochs.geometry_epoch;
        let selected: Vec<document::Handle> = app.tabs[i].scene.session.selection_set.selected.iter().copied().collect();

        let _ = plugin_dispatch_log();
        app.notify_plugins_selection_changed();
        app.notify_plugins_document_changed();
        app.notify_plugins_document_opened();
        let log = plugin_dispatch_log();

        assert_eq!(app.tabs[i].scene.epochs.geometry_epoch, epoch);
        assert_eq!(
            app.tabs[i]
                .scene
                .session.selection_set.selected
                .iter()
                .copied()
                .collect::<Vec<_>>(),
            selected
        );
        assert!(
            log.iter().all(|entry| !entry.starts_with("DocumentOpened")),
            "a start-tab-free app does not announce spurious opens: {log:?}"
        );
    }
    use crate::app::{Message, OpenCADStudio};
    use serde_json::{Value, json};

    #[test]
    fn audit_rejects_an_undeclared_entity_layer() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        assert_eq!(
            app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,0"}"#)["ok"],
            true
        );
        let i = app.active_tab;
        app.tabs[i]
            .scene
            .session.document
            .entities_mut()
            .next()
            .expect("line")
            .common_mut()
            .layer = "NOT_DECLARED".into();
        let audit =
            app.automation_op(r#"{"op":"audit","target_format":"dwg","target_version":"R14"}"#);
        assert_eq!(audit["ok"], false, "{audit}");
        assert_eq!(audit["issues"][0]["code"], "undeclared_layer", "{audit}");
    }

    #[test]
    fn save_verified_writes_reopens_hashes_and_matches_manifest() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        assert_eq!(
            app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,0"}"#)["ok"],
            true
        );
        let path = std::env::temp_dir().join(format!(
            "ocs_verified_save_{}_{}.dwg",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
        ));
        let _ = std::fs::remove_file(&path);
        let result = app
            .save_verified_request(&serde_json::json!({
                "path":path,
                "target_format":"dwg",
                "target_version":"R14",
                "overwrite":true,
            }))
            .expect("verified save");
        assert_eq!(result["verified"], true, "{result}");
        assert_eq!(result["target_version"], "AC1014", "{result}");
        assert_eq!(result["manifest"]["total"], 1, "{result}");
        assert_eq!(result["sha256"].as_str().map(str::len), Some(64));
        assert!(path.is_file());
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn manifest_ignores_dimension_display_members_but_keeps_named_block_members() {
        use document::entities::{Dimension, DimensionLinear, Line};
        use document::tables::BlockRecord;
        use document::types::Vector3;
        use document::{Document, EntityType};

        let mut document = Document::new();
        let mut detail = BlockRecord::new("DETAIL");
        detail.handle = document.allocate_handle();
        let detail_handle = detail.handle;
        document.block_records.add(detail).unwrap();
        let mut detail_line =
            Line::from_points(Vector3::new(20.0, 0.0, 0.0), Vector3::new(30.0, 0.0, 0.0));
        detail_line.common.owner_handle = detail_handle;
        document.add_entity(EntityType::Line(detail_line)).unwrap();

        let mut dimension =
            DimensionLinear::new(Vector3::new(0.0, 0.0, 0.0), Vector3::new(10.0, 0.0, 0.0));
        dimension.definition_point = Vector3::new(0.0, 5.0, 0.0);
        dimension.base.text_middle_point = Vector3::new(5.0, 5.0, 0.0);
        document
            .add_entity(EntityType::Dimension(Box::new(Dimension::Linear(
                dimension,
            ))))
            .unwrap();
        crate::modules::draw::modify::explode::bake_dimension_blocks(&mut document);

        let manifest = super::document_manifest(&document);
        assert_eq!(manifest["total"], 2, "{manifest}");
        assert_eq!(manifest["by_type"]["Dimension"], 1, "{manifest}");
        assert_eq!(manifest["by_type"]["Line"], 1, "{manifest}");
    }

    #[test]
    fn save_verified_dimension_round_trip_ignores_generated_display_block() {
        use document::entities::{Dimension, DimensionLinear, EntityType};
        use document::types::Vector3;

        let mut app = super::OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let mut dimension =
            DimensionLinear::new(Vector3::new(0.0, 0.0, 0.0), Vector3::new(10.0, 0.0, 0.0));
        dimension.definition_point = Vector3::new(0.0, 5.0, 0.0);
        dimension.base.text_middle_point = Vector3::new(5.0, 5.0, 0.0);
        app.tabs[app.active_tab]
            .scene
            .add_entity(EntityType::Dimension(Box::new(Dimension::Linear(
                dimension,
            ))));
        let path = std::env::temp_dir().join(format!(
            "ocs_verified_dimension_{}_{}.dwg",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
        ));
        let _ = std::fs::remove_file(&path);
        let result = app
            .save_verified_request(&serde_json::json!({
                "path":path,
                "target_format":"dwg",
                "target_version":"R14",
                "overwrite":true,
            }))
            .expect("dimension save_verified");
        assert_eq!(result["verified"], true, "{result}");
        assert_eq!(result["manifest"]["total"], 1, "{result}");
        assert_eq!(result["manifest"]["by_type"]["Dimension"], 1, "{result}");
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn save_verified_refreshes_current_disk_fingerprint_for_follow_up_save() {
        use document::entities::{Dimension, DimensionLinear, EntityType};
        use document::types::Vector3;

        let mut app = super::OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let mut dimension =
            DimensionLinear::new(Vector3::new(0.0, 0.0, 0.0), Vector3::new(10.0, 0.0, 0.0));
        dimension.definition_point = Vector3::new(0.0, 5.0, 0.0);
        dimension.base.text_middle_point = Vector3::new(5.0, 5.0, 0.0);
        let i = app.active_tab;
        app.tabs[i]
            .scene
            .add_entity(EntityType::Dimension(Box::new(Dimension::Linear(
                dimension,
            ))));
        let path = std::env::temp_dir().join(format!(
            "ocs_verified_dimension_follow_up_{}_{}.dwg",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
        ));
        let _ = std::fs::remove_file(&path);
        let version = app.tabs[i].scene.session.document.version;
        app.save_tab_synchronously_protected_as(i, path.clone(), version, true, false)
            .expect("initial protected save");

        let result = app
            .save_verified_request(&serde_json::json!({
                "path":path,
                "target_format":"dwg",
                "target_version":"R14",
                "overwrite":true,
            }))
            .expect("dimension save_verified");
        assert_eq!(result["verified"], true, "{result}");
        let captured = crate::io::edit_lock::FileFingerprint::capture(&path).unwrap();
        assert_eq!(app.tabs[i].disk_fingerprint.as_ref(), Some(&captured));

        let ordinary =
            app.automation_op(&serde_json::json!({"op":"save", "path":path}).to_string());
        assert_eq!(ordinary["ok"], true, "{ordinary}");
        assert!(
            !ordinary["error"]
                .as_str()
                .unwrap_or_default()
                .contains("changed outside")
        );
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn save_verified_accepts_new_dimension_with_baked_block() {
        use document::entities::{Dimension, DimensionLinear};
        use document::{EntityType, Vector3};

        let mut app = super::OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let mut d = DimensionLinear::new(Vector3::new(0.0, 0.0, 0.0), Vector3::new(10.0, 0.0, 0.0));
        d.definition_point = Vector3::new(0.0, 5.0, 0.0);
        d.base.text_middle_point = Vector3::new(5.0, 5.0, 0.0);
        app.tabs[i]
            .scene
            .session.document
            .add_entity(EntityType::Dimension(Box::new(Dimension::Linear(d))))
            .unwrap();
        let path = std::env::temp_dir().join(format!(
            "ocs_verified_dim_{}_{}.dwg",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
        ));
        let _ = std::fs::remove_file(&path);
        let result = app
            .save_verified_request(&serde_json::json!({
                "path":path,
                "target_format":"dwg",
                "overwrite":true,
            }))
            .expect("verified save of a new dimension");
        assert_eq!(result["verified"], true, "{result}");
        assert!(path.is_file());
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn explicit_target_version_parser_never_silently_defaults() {
        assert_eq!(
            crate::io::parse_target_version("R14").unwrap(),
            document::DxfVersion::AC1014
        );
        assert_eq!(
            crate::io::parse_target_version("AC1015").unwrap(),
            document::DxfVersion::AC1015
        );
        assert!(crate::io::parse_target_version("R12").is_err());
        assert!(crate::io::parse_target_version("future").is_err());
    }

    #[test]
    fn raw_dxf_audit_detects_dangling_handle_references() {
        let path =
            std::env::temp_dir().join(format!("ocs_dangling_handle_{}.dxf", std::process::id()));
        std::fs::write(&path, "  0\nLINE\n  5\n1\n330\n2\n").unwrap();
        let audit = super::audit_ascii_dxf_references(&path).unwrap();
        assert_eq!(audit["ok"], false, "{audit}");
        assert_eq!(audit["dangling_handles"], serde_json::json!(["2"]));
        let _ = std::fs::remove_file(path);
    }

    /// A reactor naming an object that is gone (as drawings from other CAD
    /// carry) is reported, but the file is sound; an owner that is gone is not.
    #[test]
    fn raw_dxf_audit_reports_dangling_reactors_without_failing() {
        let path =
            std::env::temp_dir().join(format!("ocs_dangling_reactor_{}.dxf", std::process::id()));
        std::fs::write(
            &path,
            "  0
LINE
  5
1
102
{ACAD_REACTORS
330
DEAD
102
}
330
1
",
        )
        .unwrap();
        let audit = super::audit_ascii_dxf_references(&path).unwrap();
        assert_eq!(audit["ok"], true, "{audit}");
        assert_eq!(audit["dangling_reactors"], serde_json::json!(["DEAD"]));
        assert_eq!(audit["dangling_handles"], serde_json::json!([]));
        let _ = std::fs::remove_file(path);
    }

    /// The same through save_verified: a line whose reactor names a missing
    /// object saves as DXF, as it already did as DWG.
    #[test]
    fn save_verified_dxf_tolerates_a_dangling_entity_reactor() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,0"}"#);
        {
            let document = &mut app.tabs[app.active_tab].scene.session.document;
            let handle = document.entities().next().unwrap().common().handle;
            document
                .get_entity_mut(handle)
                .unwrap()
                .common_mut()
                .reactors
                .push(document::Handle::new(0xDEAD0));
        }
        for format in ["dwg", "dxf"] {
            let path = std::env::temp_dir().join(format!(
                "ocs_dangling_reactor_save_{}.{format}",
                std::process::id()
            ));
            let _ = std::fs::remove_file(&path);
            let result = app
                .save_verified_request(&serde_json::json!({
                    "path":path,"target_format":format,"target_version":"AC1027","overwrite":true,
                }))
                .unwrap_or_else(|error| panic!("{format}: {error}"));
            assert_eq!(result["verified"], true, "{format}: {result}");
            let _ = std::fs::remove_file(path);
        }
    }

    /// SORTENTSTABLE keeps its sort handles under code 5 after its own; they
    /// are not declared handles (#2211). A record's second own handle still is.
    #[test]
    fn raw_dxf_audit_counts_only_a_records_own_handle() {
        let path = std::env::temp_dir().join(format!("ocs_sortents_{}.dxf", std::process::id()));
        std::fs::write(
            &path,
            "  0\nTEXT\n  5\n2F\n  0\nTEXT\n  5\n30\n  0\nSORTENTSTABLE\n  5\n33\n331\n2F\n  5\n30\n331\n30\n  5\n2F\n",
        )
        .unwrap();
        let audit = super::audit_ascii_dxf_references(&path).unwrap();
        assert_eq!(audit["duplicate_handles"], serde_json::json!([]), "{audit}");
        std::fs::write(&path, "  0\nTEXT\n  5\n2F\n  0\nLINE\n  5\n2F\n").unwrap();
        let audit = super::audit_ascii_dxf_references(&path).unwrap();
        assert_eq!(
            audit["duplicate_handles"],
            serde_json::json!(["2F"]),
            "{audit}"
        );
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn raw_dxf_audit_marks_binary_input_as_skipped() {
        let path = std::env::temp_dir().join(format!("ocs_binary_dxf_{}.dxf", std::process::id()));
        std::fs::write(&path, b"AutoCAD Binary DXF\r\n\x1a\0").unwrap();
        let audit = super::audit_ascii_dxf_references(&path).unwrap();
        assert_eq!(audit["ok"], true, "{audit}");
        assert_eq!(audit["skipped"], "binary_dxf", "{audit}");
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn raw_dxf_audit_detects_objects_orphaned_from_the_root_dictionary() {
        let path =
            std::env::temp_dir().join(format!("ocs_orphaned_object_{}.dxf", std::process::id()));
        std::fs::write(
            &path,
            "0\nSECTION\n2\nOBJECTS\n0\nDICTIONARY\n5\nC\n330\n0\n0\nDICTIONARY\n5\n23\n330\nC\n0\nENDSEC\n0\nEOF\n",
        )
        .unwrap();
        let audit = super::audit_ascii_dxf_references(&path).unwrap();
        assert_eq!(audit["ok"], false, "{audit}");
        assert_eq!(audit["orphaned_objects"], serde_json::json!(["23"]));
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn layout_notice_skips_grid_camera_and_scene_builds() {
        let mut app = OpenCADStudio::new_for_test();
        assert_eq!(app.automation_op(r#"{"op":"new"}"#)["ok"], true);
        assert_eq!(
            app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,10"}"#)["ok"],
            true
        );
        let i = app.active_tab;
        let scene = &mut app.tabs[i].scene;
        scene.session.document.add_layout("Review").unwrap();
        scene.set_current_layout("Review".to_string());
        let mut viewport = document::entities::Viewport::new();
        viewport.id = 2;
        viewport.width = 100.0;
        viewport.height = 50.0;
        viewport.turn_on();
        scene.add_entity(document::EntityType::Viewport(Box::new(viewport)));
        for entity in scene.session.document.entities_mut() {
            if let document::EntityType::Viewport(viewport) = entity {
                viewport.status.grid_on = true;
            }
        }
        let before = scene.tessellation.last_tess_wires.get();
        app.layout_ui.layout_settling = true;
        drop(app.view_main());
        assert_eq!(app.tabs[i].scene.tessellation.last_tess_wires.get(), before);
        let _ = app.update(crate::app::Message::Layout(LayoutMsg::Settled));
        assert!(!app.layout_ui.layout_settling);
        drop(app.view_main());
        assert!(app.tabs[i].scene.tessellation.last_tess_wires.get() > before);
    }

    #[test]
    fn batch_text_line_creates_text_and_consumes_every_token() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);

        // Regression: the content token used to be dropped once the in-place
        // editor took over, so this line created nothing while reporting ok.
        let r = app.automation_op(r#"{"op":"run","cmd":"TEXT 0,0 5 0 hello"}"#);
        assert_eq!(r["ok"], true);
        assert_eq!(r["status"], "completed", "{r}");
        assert_eq!(r["added"], 1, "{r}");
        assert_eq!(r["unconsumed"].as_array().map(|v| v.len()), Some(0), "{r}");

        let counts = app.automation_op(r#"{"op":"entities"}"#);
        assert_eq!(counts["by_type"]["Text"], 1, "{counts}");
        assert_eq!(counts["total"], 1, "no phantom entity: {counts}");
        assert_eq!(assert_one_text(&app), "hello");
    }

    #[test]
    fn multi_word_text_keeps_the_spaces() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);

        let r = app.automation_op(r#"{"op":"run","cmd":"TEXT 0,0 5 0 hello world"}"#);
        assert_eq!(r["status"], "completed", "{r}");
        assert_eq!(r["added"], 1, "{r}");
        assert_eq!(r["unconsumed"].as_array().map(|v| v.len()), Some(0), "{r}");
        let counts = app.automation_op(r#"{"op":"entities"}"#);
        assert_eq!(counts["by_type"]["Text"], 1, "{counts}");

        // The spaces between the words have to survive the token split, and the
        // whole tail (not just its first token) has to land in the entity — an
        // off-by-one in the consumed index would still pass the checks above.
        assert_eq!(assert_one_text(&app), "hello world");
    }

    #[test]
    fn zoom_extents_includes_sdf_text_outside_other_geometry() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;

        let line = app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 200,0"}"#);
        assert_eq!(line["added"], 1, "{line}");
        let text =
            app.automation_op(r#"{"op":"run","cmd":"TEXT 100,135 8 0 OPEN CAD MCP ACCEPTANCE"}"#);
        assert_eq!(text["added"], 1, "{text}");

        app.tabs[i].scene.selection.borrow_mut().view.vp_size = (1600.0, 800.0);
        app.tabs[i].scene.fit_all();
        let (_, max) = app.tabs[i]
            .scene
            .view_state.camera
            .borrow()
            .fitted_model_bounds()
            .expect("ZOOM EXTENTS did not fit the drawing");
        assert!(
            max.y >= 142.0,
            "text at y=135..143 was clipped from fitted bounds: {max:?}"
        );
    }

    #[test]
    fn a_stray_editor_is_not_hijacked_by_the_next_line() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);

        // Line 1 stops at the content step and leaves the editor open.
        let r = app.automation_op(r#"{"op":"run","cmd":"TEXT 30,0 5 0"}"#);
        assert_eq!(r["blocked_by"], "text_editor", "{r}");

        // Line 2 must not type its leftover token into that unrelated editor,
        // and — since line 2 did not open anything itself — it must not inherit
        // line 1's blocker either: a caller that polls for `completed` would
        // otherwise never get there.
        let r = app.automation_op(r#"{"op":"run","cmd":"CIRCLE 0,0 5 9"}"#);
        assert_eq!(r["added"], 1, "{r}");
        assert_eq!(r["unconsumed"][0], "9", "{r}");
        assert_eq!(r["blocked_by"], serde_json::Value::Null, "{r}");
        assert_eq!(r["status"], "completed", "{r}");
        let counts = app.automation_op(r#"{"op":"entities"}"#);
        assert_eq!(counts["by_type"]["Circle"], 1, "{counts}");
        assert!(
            counts["by_type"].get("Text").is_none(),
            "phantom text from stray editor: {counts}"
        );
    }

    #[test]
    fn run_keeps_a_commands_argument_out_of_the_command_table() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);

        // `BEDIT` takes no inline argument — it opens the picker. The word after
        // it is an unused argument of this line, not a command of its own: it
        // must neither be dispatched nor turn the call into a failure.
        let r = app.automation_op(r#"{"op":"run","cmd":"BEDIT CIRCLE"}"#);
        assert_eq!(r["ok"], true, "{r}");
        assert_eq!(r["status"], "waiting_input", "{r}");
        assert_eq!(r["blocked_by"], "modal:BlockEditPicker", "{r}");
        assert_eq!(r["unconsumed"][0], "CIRCLE", "{r}");
        assert_eq!(r["added"], 0, "the argument was run as a command: {r}");

        let counts = app.automation_op(r#"{"op":"entities"}"#);
        assert!(counts["by_type"].get("Circle").is_none(), "{counts}");
        assert!(
            app.command_line.last_error.is_none(),
            "{:?}",
            app.command_line.last_error
        );
    }

    #[test]
    fn a_standalone_option_letter_is_consumed_by_the_menu_command() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);

        // `F` is the Form option of the menu: it has to reach that command on
        // the same line, and the trailing Enter continues from there rather
        // than leaving the letter behind as unconsumed input.
        let r = app.automation_op(r#"{"op":"run","cmd":"DIMCONSTRAINT F"}"#);
        assert_eq!(r["ok"], true, "{r}");
        assert_eq!(r["unconsumed"].as_array().map(|v| v.len()), Some(0), "{r}");
        let state = app.control_state();
        assert_eq!(state["command"]["name"], "DIMCONSTRAINT", "{state}");
    }

    #[test]
    fn run_reports_leftover_tokens_instead_of_dropping_them() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);

        // The radius step ends the command, so the extra token is never asked for.
        let r = app.automation_op(r#"{"op":"run","cmd":"CIRCLE 0,0 5 9"}"#);
        assert_eq!(r["added"], 1, "{r}");
        assert_eq!(r["unconsumed"][0], "9", "{r}");

        // A fully consumed line reports nothing left over.
        let r = app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,10"}"#);
        assert_eq!(r["unconsumed"].as_array().map(|v| v.len()), Some(0), "{r}");
    }

    #[test]
    fn text_without_content_reports_the_open_editor() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);

        let r = app.automation_op(r#"{"op":"run","cmd":"TEXT 0,0 5 0"}"#);
        assert_eq!(r["status"], "waiting_input", "{r}");
        assert_eq!(r["blocked_by"], "text_editor", "{r}");
        let counts = app.automation_op(r#"{"op":"entities"}"#);
        assert_eq!(counts["total"], 0, "{counts}");

        // The same editor can be finished through the control-surface messages.
        let _ = app.update(crate::app::Message::TextInline(crate::ui::messages::TextInlineMsg::Input("hello".into())));
        let _ = app.update(crate::app::Message::TextInline(crate::ui::messages::TextInlineMsg::Ok));
        let counts = app.automation_op(r#"{"op":"entities"}"#);
        assert_eq!(counts["by_type"]["Text"], 1, "{counts}");
    }

    #[test]
    fn a_command_still_waiting_is_named_as_the_blocker() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);

        let r = app.automation_op(r#"{"op":"run","cmd":"LINE"}"#);
        assert_eq!(r["status"], "waiting_input", "{r}");
        assert_eq!(r["blocked_by"], "command", "{r}");
    }

    /// The text of the single `Text` entity in the drawing (panics otherwise).
    fn assert_one_text(app: &OpenCADStudio) -> String {
        let i = app.active_tab;
        let texts: Vec<String> = app.tabs[i]
            .scene
            .session.document
            .entities()
            .filter_map(|e| match e {
                document::EntityType::Text(t) => Some(t.value.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(
            texts.len(),
            1,
            "expected exactly one Text entity, got {texts:?}"
        );
        texts.into_iter().next().unwrap()
    }

    #[test]
    fn automation_ops_round_trip() {
        let mut app = OpenCADStudio::new_for_test();

        let r = app.automation_op(r#"{"op":"new"}"#);
        assert_eq!(r["ok"], true);
        assert_eq!(r["total"], 0);

        // A synchronous command runs through the real dispatcher.
        let r = app.automation_op(r#"{"op":"run","cmd":"PDMODE 3"}"#);
        assert_eq!(r["ok"], true);
        assert_eq!(r["cmd"], "PDMODE 3");

        // A draw command with coordinates creates real geometry.
        let r = app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,10 10,20"}"#);
        assert_eq!(r["ok"], true);
        assert_eq!(r["added"], 2); // two segments → two Line entities
        let r = app.automation_op(r#"{"op":"run","cmd":"CIRCLE 5,5 3"}"#);
        assert_eq!(r["added"], 1);

        let r = app.automation_op(r#"{"op":"entities"}"#);
        assert_eq!(r["ok"], true);
        assert_eq!(r["total"], 3);
        assert_eq!(r["by_type"]["Line"], 2);
        assert_eq!(r["by_type"]["Circle"], 1);

        // query returns per-entity detail and honours a type filter.
        let r = app.automation_op(r#"{"op":"query","type":"Circle"}"#);
        assert_eq!(r["count"], 1);
        assert_eq!(r["entities"][0]["type"], "Circle");
        assert_eq!(r["entities"][0]["radius"], 3.0);

        // select by type, then a selection command acts on it.
        let r = app.automation_op(r#"{"op":"select","type":"Line"}"#);
        assert_eq!(r["selected"], 2);
        app.automation_op(r#"{"op":"run","cmd":"ERASE"}"#);
        let r = app.automation_op(r#"{"op":"entities"}"#);
        assert_eq!(r["total"], 1); // only the Circle remains

        // undo restores the erased lines.
        let r = app.automation_op(r#"{"op":"undo"}"#);
        assert_eq!(r["total"], 3);

        // move a selected entity by a displacement.
        app.automation_op(r#"{"op":"select","type":"Circle"}"#);
        app.automation_op(r#"{"op":"run","cmd":"MOVE 0,0 100,0"}"#);
        let r = app.automation_op(r#"{"op":"query","type":"Circle"}"#);
        assert_eq!(r["entities"][0]["center"][0], 105.0); // 5 + 100

        // Errors are reported, never panics.
        assert_eq!(app.automation_op(r#"{"op":"bogus"}"#)["ok"], false);
        assert_eq!(app.automation_op("not json")["ok"], false);
        assert_eq!(app.automation_op(r#"{"op":"run"}"#)["ok"], false);
    }

    #[test]
    fn select_clear_starts_empty_and_still_applies_the_filter() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let _ = app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,0"}"#);
        let _ = app.automation_op(r#"{"op":"run","cmd":"LINE 0,5 10,5"}"#);
        let _ = app.automation_op(r#"{"op":"run","cmd":"CIRCLE 5,5 3"}"#);

        // `clear` means "start from an empty selection", not "select nothing":
        // the filter that follows must still reach the drawing.
        let r = app.automation_op(r#"{"op":"select","clear":true,"type":"Line"}"#);
        assert_eq!(r["ok"], true, "{r}");
        assert_eq!(r["selected"], 2, "{r}");

        let q = app.automation_op(r#"{"op":"query","type":"Circle"}"#);
        let circle = q["entities"][0]["handle"].as_str().unwrap().to_string();
        let r = app.automation_op(&format!(
            r#"{{"op":"select","clear":true,"handles":["{circle}"]}}"#
        ));
        assert_eq!(r["selected"], 1, "{r}");

        // With nothing to apply, `clear` alone still empties the selection.
        let r = app.automation_op(r#"{"op":"select","clear":true}"#);
        assert_eq!(r["selected"], 0, "{r}");
    }

    #[test]
    fn select_window_uses_the_active_viewport_camera_and_model_geometry() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let _ = app.automation_op(r#"{"op":"run","cmd":"CIRCLE 5000,2500 5"}"#);
        let scene = &mut app.tabs[app.active_tab].scene;
        scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
        scene.add_layout("Sheet").unwrap();
        scene.set_current_layout("Sheet".into());
        let mut vp = document::entities::Viewport::new();
        vp.id = 2;
        vp.center = document::types::Vector3::new(100., 80., 0.);
        vp.width = 120.;
        vp.height = 60.;
        vp.view_height = 60.;
        vp.view_target = document::types::Vector3::new(5000., 2500., 0.);
        vp.turn_on();
        let handle = scene.add_entity(document::EntityType::Viewport(Box::new(vp)));
        scene.session.active_viewport = Some(handle);
        assert!(scene.viewport_edit_frame((800., 600.)).is_some());

        for (window, crossing, expected) in [
            ([4990, 2490, 5010, 2510], false, 1),
            ([5003, 2503, 5012, 2512], false, 0),
            ([5003, 2503, 5012, 2512], true, 1),
        ] {
            let request = serde_json::json!({
                "op": "select", "clear": true, "window": window, "crossing": crossing,
            });
            let result = app.automation_op(&request.to_string());
            assert_eq!(result["selected"], expected, "{result}");
        }
    }

    /// A window selects what it wholly contains; `crossing` is the mirror box
    /// that also takes what it only touches. Both came back empty for every
    /// box, the containing one included.
    #[test]
    fn select_window_takes_what_it_contains_and_crossing_what_it_touches() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let _ = app.automation_op(r#"{"op":"run","cmd":"CIRCLE 0,0 5"}"#);
        let i = app.active_tab;
        app.tabs[i].scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);

        let r = app.automation_op(r#"{"op":"select","clear":true,"window":[-10,-10,10,10]}"#);
        assert_eq!(r["selected"], 1, "window around the whole circle: {r}");

        let r = app.automation_op(r#"{"op":"select","clear":true,"window":[3,3,12,12]}"#);
        assert_eq!(r["selected"], 0, "window only grazing the circle: {r}");

        let r = app
            .automation_op(r#"{"op":"select","clear":true,"window":[3,3,12,12],"crossing":true}"#);
        assert_eq!(r["selected"], 1, "crossing box over the circle's edge: {r}");
    }

    /// The third ask of the same reading: a block reference had to be picked
    /// with a viewport click because a scripted box found nothing in it.
    #[test]
    fn select_takes_a_block_reference_by_what_it_draws() {
        use document::entities::{EntityType, Insert, Line};
        use document::types::Vector3;

        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        app.tabs[i].scene.define_block_raw(
            "SELECT_REF",
            Vector3::ZERO,
            vec![EntityType::Line(Line::from_points(
                Vector3::new(10.0, 5.0, 0.0),
                Vector3::new(20.0, 10.0, 0.0),
            ))],
        );
        app.tabs[i].scene.add_entity(EntityType::Insert(Box::new(Insert::new(
            "SELECT_REF".to_string(),
            Vector3::new(-40.0, 0.0, 0.0),
        ))));
        app.tabs[i].scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
        app.tabs[i].scene.fit_all();

        let r = app.automation_op(r#"{"op":"select","clear":true,"window":[-31,4,-19,11]}"#);
        assert_eq!(
            r["selected"], 1,
            "a window over what the reference draws: {r}"
        );

        let r = app.automation_op(r#"{"op":"select","clear":true,"window":[-45,-6,-35,4]}"#);
        assert_eq!(
            r["selected"], 0,
            "a window around the insertion point alone, where nothing paints: {r}"
        );
    }

    /// The read path answers for a reference with the same box the shared
    /// measurement gives: the definition's geometry carried through the
    /// insertion transform, not the insertion point.
    #[test]
    fn the_entity_read_reports_a_reference_box_from_the_geometry_it_draws() {
        use document::entities::{EntityType, Insert, Line};
        use document::types::Vector3;

        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        app.tabs[i].scene.define_block_raw(
            "READ_REF",
            Vector3::ZERO,
            vec![
                EntityType::Line(Line::from_points(
                    Vector3::ZERO,
                    Vector3::new(20.0, 0.0, 0.0),
                )),
                EntityType::Line(Line::from_points(
                    Vector3::ZERO,
                    Vector3::new(0.0, 10.0, 0.0),
                )),
            ],
        );
        let mut insert = Insert::new("READ_REF".to_string(), Vector3::new(100.0, 100.0, 0.0))
            .with_uniform_scale(2.0);
        insert.rotation = 30.0_f64.to_radians();
        app.tabs[i].scene.add_entity(EntityType::Insert(Box::new(insert)));

        let r = app
            .automation_op(r#"{"op":"query","type":"INSERT","detail":"full","fields":["bounds"]}"#);
        let bounds = &r["entities"][0]["bounds"];
        let at = |path: &str, axis: usize| bounds[path][axis].as_f64().unwrap();
        assert!((at("min", 0) - 90.0).abs() < 1e-3, "box min x: {bounds}");
        assert!((at("min", 1) - 100.0).abs() < 1e-3, "box min y: {bounds}");
        assert!(
            (at("max", 0) - 134.641_016_2).abs() < 1e-3,
            "box max x: {bounds}"
        );
        assert!(
            (at("max", 1) - 137.320_508_1).abs() < 1e-3,
            "box max y: {bounds}"
        );
    }

    #[test]
    fn block_reference_query_exposes_instance_attributes() {
        use document::entities::{AttributeEntity, EntityType, Insert};
        use document::types::Vector3;

        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let mut insert = Insert::new("A_CPT", Vector3::new(12.0, 34.0, 5.0));
        insert.common.layer = "Equipment".to_string();
        insert
            .attributes
            .push(AttributeEntity::simple("COMPANY", "BPH"));
        insert
            .attributes
            .push(AttributeEntity::simple("STATUS", "ACTIVE"));
        app.tabs[i].scene.add_entity(EntityType::Insert(Box::new(insert)));

        let result = app
            .automation_op(r#"{"op":"query","type":"Insert","layer":"Equipment","detail":"full"}"#);
        assert_eq!(result["count"], 1);
        assert_eq!(result["entities"][0]["type"], "Block Reference");
        assert_eq!(result["entities"][0]["block"], "A_CPT");
        assert_eq!(
            result["entities"][0]["position"],
            serde_json::json!([12.0, 34.0, 5.0])
        );
        assert_eq!(result["entities"][0]["attributes"]["COMPANY"], "BPH");
        assert_eq!(result["entities"][0]["attributes"]["STATUS"], "ACTIVE");
        assert_eq!(
            result["entities"][0]["properties"]["attributes"][0]["value"],
            "BPH"
        );

        let selected = app.automation_op(r#"{"op":"select","type":"Insert"}"#);
        assert_eq!(selected["selected"], 1);
    }

    /// The measured target: a definition holding a line from `(0,0)` to
    /// `(10,0)` and an attribute definition at `(2,1)` with height `0.2`,
    /// inserted at `(20,5)` with scale `2` and rotation `30`, reports its
    /// attribute child at `(22.4641, 8.73205)` with height `0.4` and rotation
    /// `0.523599` — the child's own world values, not the definition's.
    #[test]
    fn a_reference_read_reports_its_attribute_children_in_world_coordinates() {
        use crate::command::CadCommand;
        use crate::modules::insert::insert_block::InsertBlockCommand;
        use crate::ui::window::insert_attr_dialog::InsertAttrMsg;
        use document::entities::{AttributeDefinition, EntityType, Line};
        use document::types::Vector3;

        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        app.tabs[i].scene.session.document.header.attribute_dialog = true;
        let mut attdef =
            AttributeDefinition::new("TAG1".to_string(), "Tag one".to_string(), String::new());
        attdef.insertion_point = Vector3::new(2.0, 1.0, 0.0);
        attdef.height = 0.2;
        app.tabs[i].scene.define_block_raw(
            "PARITY_CHILD",
            Vector3::ZERO,
            vec![
                EntityType::Line(Line::from_points(
                    Vector3::ZERO,
                    Vector3::new(10.0, 0.0, 0.0),
                )),
                EntityType::AttributeDefinition(Box::new(attdef)),
            ],
        );

        let mut cmd = InsertBlockCommand::classic_for_block(
            "PARITY_CHILD".to_string(),
            Vec::new(),
            String::new(),
        );
        let _ = cmd.on_point(glam::DVec3::new(20.0, 5.0, 0.0));
        let _ = cmd.on_text_input("2");
        let _ = cmd.on_text_input("2");
        let parked = cmd
            .on_text_input("30")
            .expect("the last prompt parks the placement on the attribute form");
        app.tabs[i].active_cmd = Some(Box::new(cmd));
        let _ = app.apply_cmd_result(parked);
        assert_eq!(
            app.active_modal,
            Some(crate::app::ModalKind::InsertAttributes),
            "the placement is parked on the attribute form"
        );
        let _ = app.update(Message::InsertAttrDialog(InsertAttrMsg::Ok));

        let result = app.automation_op(r#"{"op":"query","type":"Insert","detail":"full"}"#);
        assert_eq!(
            result["count"], 1,
            "the placement wrote one reference: {result}"
        );
        let children = result["entities"][0]["attribute_children"]
            .as_array()
            .expect("the reference's attribute children");
        assert_eq!(children.len(), 1, "one child, as defined: {result}");
        let child = &children[0];
        assert_eq!(child["tag"], "TAG1");
        assert_eq!(child["normal"], serde_json::json!([0.0, 0.0, 1.0]));
        let position = child["position"].as_array().expect("the child position");
        let point: Vec<f64> = position.iter().map(|v| v.as_f64().unwrap()).collect();
        assert!(
            (point[0] - 22.464102).abs() < 1e-4 && (point[1] - 8.732051).abs() < 1e-4,
            "the child is at {point:?}, expected (22.464102, 8.732051)"
        );
        assert!(
            (child["height"].as_f64().unwrap() - 0.4).abs() < 1e-9,
            "the insert's scale reaches the child's own height: {child}"
        );
        assert!(
            (child["rotation"].as_f64().unwrap() - std::f64::consts::FRAC_PI_6).abs() < 1e-5,
            "the child carries its own rotation, in radians: {child}"
        );
    }

    #[test]
    fn envelope_mutations_work_headless_without_a_session_id() {
        // The --serve path never hands out a descriptor, so its clients send
        // envelope requests with no session_id; only a *wrong* one is refused.
        // Mutations still address the active document explicitly.
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let state = app.automation_op(r#"{"protocol":1,"op":"state"}"#);
        let doc = state["document_id"].as_u64().unwrap();
        let r = app.automation_op(&format!(
            r#"{{"protocol":1,"op":"run","request_id":"env-1","document_id":{doc},"cmd":"LINE 0,0 10,10"}}"#
        ));
        assert_eq!(r["ok"], true, "{}", r["error"]);
        assert_eq!(r["status"], "completed");
        let summary = app.automation_op(r#"{"op":"entities"}"#);
        assert_eq!(summary["total"], 1);
        // A wrong session_id is still rejected.
        let r = app.automation_op(&format!(
            r#"{{"protocol":1,"op":"run","request_id":"env-2","session_id":"deadbeef","document_id":{doc},"cmd":"LINE 0,0 1,1"}}"#
        ));
        assert_eq!(r["ok"], false);
        assert_eq!(r["code"], "session_changed");
    }

    #[test]
    fn wblock_op_writes_selected_handles_to_a_new_drawing() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,10"}"#);
        app.automation_op(r#"{"op":"run","cmd":"CIRCLE 5,5 3"}"#);
        let state = app.automation_op(r#"{"protocol":1,"op":"state"}"#);
        let doc = state["document_id"].as_u64().unwrap();
        let query = app.automation_op(r#"{"op":"query","detail":"summary"}"#);
        let handles: Vec<String> = query["entities"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| format!("\"{}\"", e["handle"].as_str().unwrap()))
            .collect();

        let path = std::env::temp_dir().join(format!("ocs_wblock_{}.dxf", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let p = path.to_string_lossy().replace('\\', "\\\\");
        let r = app.automation_op(&format!(
            r#"{{"protocol":1,"op":"wblock","request_id":"wb-1","document_id":{doc},"path":"{p}","handles":[{}]}}"#,
            handles.join(",")
        ));
        assert_eq!(r["ok"], true, "{}", r["error"]);
        assert_eq!(r["result"]["entities"], 2);
        assert_eq!(r["status"], "completed");

        // Reopening the export holds exactly the wblocked entities.
        let opened = app.automation_op(&format!(r#"{{"op":"open","path":"{p}"}}"#));
        assert_eq!(opened["ok"], true, "{}", opened["error"]);
        assert_eq!(opened["total"], 2);
        drop(app);
        let sidecar = path.with_file_name(format!(
            ".{}.ocs.lock",
            path.file_name().unwrap().to_string_lossy()
        ));
        let _ = std::fs::remove_file(sidecar);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn open_op_keeps_orthomode_through_save() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        app.tabs[i].scene.session.document.header.ortho_mode = true;
        let path = std::env::temp_dir().join(format!("ocs_ortho_{}.dxf", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let p = path.to_string_lossy().replace('\\', "\\\\");
        // Written straight from the document, not through save's stamping.
        crate::io::save(&app.tabs[i].scene.session.document, &path).unwrap();

        let mut app = OpenCADStudio::new_for_test();
        let opened = app.automation_op(&format!(r#"{{"op":"open","path":"{p}"}}"#));
        assert_eq!(opened["ok"], true, "{}", opened["error"]);
        let saved = app.automation_op(&format!(r#"{{"op":"save","path":"{p}"}}"#));
        assert_eq!(saved["ok"], true, "{}", saved["error"]);
        let reopened = app.automation_op(&format!(r#"{{"op":"open","path":"{p}"}}"#));
        assert_eq!(reopened["ok"], true, "{}", reopened["error"]);
        let i = app.active_tab;
        assert!(app.tabs[i].scene.session.document.header.ortho_mode);
        drop(app);
        let sidecar = path.with_file_name(format!(
            ".{}.ocs.lock",
            path.file_name().unwrap().to_string_lossy()
        ));
        let _ = std::fs::remove_file(sidecar);
        let _ = std::fs::remove_file(&path);
    }

    /// A drawing with lines near UTM coordinates at elevation 600, a paper
    /// layout, and two UCSs: the header's (moved onto the drawing and turned
    /// -6.55°, as a file keeps it when it was saved while working inside a
    /// paper viewport with its own UCS) and the `*Active` VPORT's world UCS.
    /// Saved to a temporary DXF and opened in a fresh app.
    fn open_drawing_with_header_and_active_vport_ucs(
        tag: &str,
        saved_in_model: bool,
        vport_keeps_its_ucs: bool,
    ) -> (OpenCADStudio, std::path::PathBuf) {
        use document::types::Vector3;
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let doc = &mut app.tabs[i].scene.session.document;
        let angle = (-6.55_f64).to_radians();
        doc.header.model_space_ucs_origin = Vector3::new(350795.8164, 6297121.3087, 605.113);
        doc.header.model_space_ucs_x_axis = Vector3::new(angle.cos(), angle.sin(), 0.0);
        doc.header.model_space_ucs_y_axis = Vector3::new(-angle.sin(), angle.cos(), 0.0);
        doc.header.show_model_space = saved_in_model;
        for v in doc.vports.iter_mut() {
            if v.name.trim_start_matches('*').eq_ignore_ascii_case("active") {
                v.ucs_per_viewport = vport_keeps_its_ucs;
                v.ucs_origin = Vector3::ZERO;
                v.ucs_x_axis = Vector3::UNIT_X;
                v.ucs_y_axis = Vector3::UNIT_Y;
            }
        }
        for k in 0..=20 {
            let x = 350000.0 + 100.0 * k as f64;
            let mut line = document::entities::Line::new();
            line.start = Vector3::new(x, 6297000.0, 600.0);
            line.end = Vector3::new(x, 6298000.0, 600.0);
            doc.add_entity(document::EntityType::Line(line)).unwrap();
        }
        doc.add_layout("Sheet").unwrap();
        let path = std::env::temp_dir().join(format!("ocs_ucs_{tag}_{}.dxf", std::process::id()));
        let _ = std::fs::remove_file(&path);
        crate::io::save(&app.tabs[i].scene.session.document, &path).unwrap();

        let mut app = OpenCADStudio::new_for_test();
        let p = path.to_string_lossy().replace('\\', "\\\\");
        let opened = app.automation_op(&format!(r#"{{"op":"open","path":"{p}"}}"#));
        assert_eq!(opened["ok"], true, "{}", opened["error"]);
        (app, path)
    }

    /// To the sheet and back to Model, as a user opening the drawing does.
    fn switch_to_model(app: &mut OpenCADStudio) {
        let state = app.automation_op(r#"{"protocol":1,"op":"state"}"#);
        let doc = state["document_id"].as_u64().unwrap();
        for (k, name) in ["Sheet", "Model"].iter().enumerate() {
            let r = app.automation_op(&format!(
                r#"{{"protocol":1,"op":"layout_activate","request_id":"la-{k}","document_id":{doc},"name":"{name}"}}"#
            ));
            assert_eq!(r["ok"], true, "{}", r["error"]);
            assert_eq!(app.tabs[app.active_tab].scene.session.current_layout, *name);
        }
    }

    fn remove_with_sidecar(path: &std::path::Path) {
        let sidecar = path.with_file_name(format!(
            ".{}.ocs.lock",
            path.file_name().unwrap().to_string_lossy()
        ));
        let _ = std::fs::remove_file(sidecar);
        let _ = std::fs::remove_file(path);
    }

    // Saved in a layout, the header holds the UCS of the paper viewport worked
    // in last; the Model tab has its own in the `*Active` VPORT, which keeps
    // one (UCSVP). Model opens in that one, so a window typed in world
    // coordinates lands on the drawing instead of off in the turned UCS.
    #[test]
    fn a_drawing_saved_in_a_layout_opens_model_in_its_active_vport_ucs() {
        let (mut app, path) = open_drawing_with_header_and_active_vport_ucs("layout", false, true);
        assert!(!app.tabs[app.active_tab].scene.session.document.header.show_model_space);
        switch_to_model(&mut app);
        let i = app.active_tab;
        assert!(
            app.tabs[i].active_ucs.is_none(),
            "Model took the header UCS of a paper viewport: {:?}",
            app.tabs[i].active_ucs.as_ref().map(|u| (u.origin, u.x_axis))
        );
        app.tabs[i].scene.selection.borrow_mut().view.vp_size = (1600.0, 900.0);
        let r = app.automation_op(r#"{"op":"run","cmd":"ZOOM W 350000,6297000 352000,6298000"}"#);
        assert_eq!(r["ok"], true, "{}", r["error"]);
        let target = app.tabs[i].scene.view_state.camera.borrow().target;
        assert!(
            (target.x - 351000.0).abs() < 1.0 && (target.y - 6297500.0).abs() < 1.0,
            "ZOOM W framed {target:?}, not the window"
        );
        drop(app);
        remove_with_sidecar(&path);
    }

    // Saved in Model, the header UCS is the Model tab's current one.
    #[test]
    fn a_drawing_saved_in_model_keeps_its_header_ucs() {
        let (mut app, path) = open_drawing_with_header_and_active_vport_ucs("model", true, true);
        let i = app.active_tab;
        assert_eq!(app.tabs[i].scene.session.current_layout, "Model");
        let ucs = app.tabs[i].active_ucs.as_ref().expect("the header UCS");
        assert!((ucs.origin.x - 350795.8164).abs() < 1e-3 && (ucs.origin.y - 6297121.3087).abs() < 1e-3);
        drop(app);
        remove_with_sidecar(&path);
    }

    // An `*Active` VPORT that keeps no UCS of its own follows the current
    // (header) one, also when the drawing was saved in a layout.
    #[test]
    fn an_active_vport_without_its_own_ucs_follows_the_header_ucs() {
        let (mut app, path) = open_drawing_with_header_and_active_vport_ucs("noucsvp", false, false);
        switch_to_model(&mut app);
        let i = app.active_tab;
        let ucs = app.tabs[i].active_ucs.as_ref().expect("the header UCS");
        assert!((ucs.origin.x - 350795.8164).abs() < 1e-3 && (ucs.origin.y - 6297121.3087).abs() < 1e-3);
        drop(app);
        remove_with_sidecar(&path);
    }

    #[test]
    fn wblock_op_exports_a_block_definition() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let mut line = document::entities::Line::new();
        line.start = document::types::Vector3::new(0.0, 0.0, 0.0);
        line.end = document::types::Vector3::new(10.0, 0.0, 0.0);
        let handle = app.tabs[i]
            .scene
            .session.document
            .add_entity(document::EntityType::Line(line))
            .unwrap();
        let mut br = document::tables::BlockRecord::new("A_CPT");
        br.handle = app.tabs[i].scene.session.document.allocate_handle();
        br.entity_handles = vec![handle];
        app.tabs[i].scene.session.document.block_records.add(br).unwrap();
        let state = app.automation_op(r#"{"protocol":1,"op":"state"}"#);
        let doc = state["document_id"].as_u64().unwrap();

        let path =
            std::env::temp_dir().join(format!("ocs_wblock_block_{}.dxf", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let p = path.to_string_lossy().replace('\\', "\\\\");
        let r = app.automation_op(&format!(
            r#"{{"protocol":1,"op":"wblock","request_id":"wb-2","document_id":{doc},"path":"{p}","block":"A_CPT"}}"#
        ));
        assert_eq!(r["ok"], true, "{}", r["error"]);
        assert_eq!(r["result"]["entities"], 1);

        let opened = app.automation_op(&format!(r#"{{"op":"open","path":"{p}"}}"#));
        assert_eq!(opened["total"], 1);
        drop(app);
        let sidecar = path.with_file_name(format!(
            ".{}.ocs.lock",
            path.file_name().unwrap().to_string_lossy()
        ));
        let _ = std::fs::remove_file(sidecar);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn wblock_op_rejects_bad_requests_without_touching_files() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let state = app.automation_op(r#"{"protocol":1,"op":"state"}"#);
        let doc = state["document_id"].as_u64().unwrap();
        let r = app.automation_op(&format!(
            r#"{{"protocol":1,"op":"wblock","request_id":"wb-3","document_id":{doc},"path":"out.dxf"}}"#
        ));
        assert_eq!(r["ok"], false);
        assert_eq!(r["code"], "selection_required");
        let r = app.automation_op(&format!(
            r#"{{"protocol":1,"op":"wblock","request_id":"wb-4","document_id":{doc},"path":"out.dxf","handles":["ZZ"]}}"#
        ));
        assert_eq!(r["ok"], false);
        assert_eq!(r["code"], "invalid_handle");
    }

    #[test]
    fn plot_op_writes_a_pdf_of_model_space() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 100,80"}"#);
        app.automation_op(r#"{"op":"run","cmd":"CIRCLE 50,40 20"}"#);
        let state = app.automation_op(r#"{"protocol":1,"op":"state"}"#);
        let doc = state["document_id"].as_u64().unwrap();
        let path = std::env::temp_dir().join(format!("ocs_plot_{}.pdf", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let p = path.to_string_lossy().replace('\\', "\\\\");
        let r = app.automation_op(&format!(
            r#"{{"protocol":1,"op":"plot","request_id":"plot-1","document_id":{doc},"path":"{p}"}}"#
        ));
        assert_eq!(r["ok"], true, "{}", r["error"]);
        assert_eq!(r["result"]["pages"], 1);
        let bytes = std::fs::read(&path).expect("plotted pdf exists");
        assert!(bytes.starts_with(b"%PDF"), "not a PDF");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn plot_op_validates_layout_and_window_arguments() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let state = app.automation_op(r#"{"protocol":1,"op":"state"}"#);
        let doc = state["document_id"].as_u64().unwrap();
        let p = std::env::temp_dir()
            .join("ocs_plot_bad.pdf")
            .to_string_lossy()
            .replace('\\', "\\\\");
        let r = app.automation_op(&format!(
            r#"{{"protocol":1,"op":"plot","request_id":"plot-2","document_id":{doc},"path":"{p}","layout":"NOPE"}}"#
        ));
        assert_eq!(r["ok"], false);
        assert_eq!(r["code"], "layout_missing");
        let r = app.automation_op(&format!(
            r#"{{"protocol":1,"op":"plot","request_id":"plot-3","document_id":{doc},"path":"{p}","area":"window"}}"#
        ));
        assert_eq!(r["ok"], false);
        assert_eq!(r["code"], "window_required");
    }

    #[test]
    fn query_rejects_a_field_no_matched_entity_carries() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let _ = app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,0"}"#);

        // A requested field has to come back. Answering with the handle alone
        // reads as "this entity has no such value", which is a different claim
        // and the caller cannot tell the two apart.
        let r = app.automation_op(
            r#"{"op":"query","type":"Line","detail":"full","fields":["actual_measurement"]}"#,
        );
        assert_eq!(r["ok"], false, "{r}");
        assert!(
            r["error"]
                .as_str()
                .unwrap_or_default()
                .contains("actual_measurement"),
            "{r}"
        );

        // A field the entity does carry still comes through on its own.
        let r =
            app.automation_op(r#"{"op":"query","type":"Line","detail":"full","fields":["layer"]}"#);
        assert_eq!(r["ok"], true, "{r}");
        assert!(r["entities"][0].get("layer").is_some(), "{r}");
        assert!(r["entities"][0].get("bounds").is_none(), "{r}");
    }

    #[test]
    fn query_pages_add_up_to_the_whole_answer() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        for command in ["LINE 0,0 10,0", "CIRCLE 5,5 2", "LINE 0,9 10,9", "LINE 0,3 10,3"] {
            let _ = app.automation_op(&json!({"op": "run", "cmd": command}).to_string());
        }
        for query in [
            json!({}),
            json!({"near": [5, 4]}),
            json!({"type": "Line"}),
            json!({"where": [{"path": "/type", "op": "eq", "value": "Line"}]}),
            json!({"fields": ["type", "space"]}),
        ] {
            let mut ask = |offset: usize, limit: usize| {
                let mut request = query.clone();
                request["op"] = json!("query");
                request["offset"] = json!(offset);
                request["limit"] = json!(limit);
                app.automation_op(&request.to_string())
            };
            let whole = ask(0, 100);
            let all = whole["entities"].as_array().expect("entities").clone();
            assert!(all.len() >= 3, "{whole}");
            for (offset, entity) in all.iter().enumerate() {
                let page = ask(offset, 1);
                assert_eq!(page["entities"], json!([entity]), "{query} at {offset}");
                assert_eq!(page["count"], all.len());
                let next = (offset + 1 < all.len()).then_some(offset + 1);
                assert_eq!(page["next_offset"], json!(next));
            }
            let past = ask(all.len() + 5, 1);
            assert_eq!(past["entities"], json!([]));
            assert_eq!(past["count"], all.len());
        }

        // Only the circle has a radius; its page is not the one asked for.
        let elsewhere = app.automation_op(r#"{"op":"query","limit":1,"fields":["radius"]}"#);
        let full = app.automation_op(r#"{"op":"query","fields":["radius"]}"#);
        assert_eq!(elsewhere["ok"], full["ok"], "{elsewhere}");
        assert_eq!(elsewhere["error"], full["error"]);
        assert_eq!(elsewhere["entities"][0], full["entities"][0]);
    }

    #[test]
    fn query_where_resolves_summary_and_full_record_paths() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let created = mutate(
            &mut app,
            r#"{"protocol":1,"op":"entities_create","request_id":"where-record-paths","document_id":{doc},"entities":[
                {"type":"Line","start":[0,0],"end":[10,0],"color":1},
                {"type":"Solid","corners":[[0,0,0],[2,0,0],[0,2,0]],"color":1},
                {"type":"Solid","corners":[[3,0,0],[5,0,0],[3,2,0]],"color":2}
            ]}"#,
        );
        assert_eq!(created["ok"], true, "{created}");

        for detail in ["summary", "geometry", "full"] {
            let q = app.automation_op(&format!(
                r#"{{"op":"query","type":"Line","detail":"{detail}","where":[{{"path":"/layer","op":"eq","value":"0"}}]}}"#
            ));
            assert_eq!(q["ok"], true, "{q}");
            assert_eq!(q["count"], 1, "{q}");
            assert_eq!(q["entities"][0]["layer"], "0");
        }

        let q = app.automation_op(
            r#"{"op":"query","type":"Solid","detail":"full","where":[{"path":"/properties/common/color/Index","op":"eq","value":1}]}"#,
        );
        assert_eq!(q["ok"], true, "{q}");
        assert_eq!(q["count"], 1, "{q}");
        assert_eq!(
            q["entities"][0]["properties"]["common"]["color"]["Index"],
            1
        );

        let q = app.automation_op(
            r#"{"op":"query","detail":"full","where":[{"path":"/type","op":"eq","value":"Solid"},{"path":"/properties/common/color/Index","op":"eq","value":1}]}"#,
        );
        assert_eq!(q["ok"], true, "{q}");
        assert_eq!(q["count"], 1, "{q}");

        let q = app.automation_op(
            r#"{"op":"query","type":"Solid","detail":"full","where":[{"path":"properties/common/color/Index","op":"eq","value":1}]}"#,
        );
        assert_eq!(q["ok"], false, "{q}");
    }

    #[test]
    fn text_entities_expose_plain_text_and_usable_bounds() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let mtext = document::MText::with_value(
            "\\A1;10.5000",
            document::types::Vector3::new(10.0, 20.0, 0.0),
        );
        app.tabs[i]
            .scene
            .add_entity(document::EntityType::MText(Box::new(mtext)));

        let q = app.automation_op(
            r#"{"op":"query","type":"MTEXT","detail":"full","fields":["value","text","height","bounds"]}"#,
        );
        assert_eq!(q["count"], 1);
        assert_eq!(q["entities"][0]["value"], "\\A1;10.5000");
        assert_eq!(q["entities"][0]["text"], "10.5000");
        let min_x = q["entities"][0]["bounds"]["min"][0].as_f64().unwrap();
        let max_x = q["entities"][0]["bounds"]["max"][0].as_f64().unwrap();
        assert!(max_x > min_x, "text bounds must have width");
    }

    // ---------- entity operations (P0) ----------

    /// Envelope mutation against the active document: fills `{doc}` with the
    /// document_id read from state, like every external client must.
    fn mutate(app: &mut OpenCADStudio, request: &str) -> Value {
        let state = app.automation_op(r#"{"protocol":1,"op":"state"}"#);
        let doc = state["document_id"].as_u64().unwrap();
        app.automation_op(&request.replacen("{doc}", &doc.to_string(), 1))
    }

    #[test]
    fn held_transaction_commits_as_one_undo_step_and_rolls_back() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let point = |request_id: &str, x: i32| {
            format!(
                r#"{{"protocol":1,"op":"entities_create","request_id":"{request_id}","document_id":{{doc}},"client_id":"tx-client","entities":[{{"type":"Point","location":[{x},0]}}]}}"#
            )
        };
        let began = mutate(
            &mut app,
            r#"{"protocol":1,"op":"tx_begin","request_id":"tx-a","document_id":{doc},"client_id":"tx-client","label":"Two points"}"#,
        );
        assert_eq!(began["ok"], true, "{began}");
        assert_eq!(began["result"]["tx_id"], "tx-a");

        let busy = mutate(
            &mut app,
            r#"{"protocol":1,"op":"tx_begin","request_id":"tx-b","document_id":{doc},"client_id":"other-client"}"#,
        );
        assert_eq!(busy["code"], "transaction_busy", "{busy}");

        for (request_id, x) in [("p1", 0), ("p2", 10)] {
            let created = mutate(&mut app, &point(request_id, x));
            assert_eq!(created["ok"], true, "{created}");
        }
        assert_eq!(count_type(&mut app, "Point"), 2);

        let listed = app.automation_op(r#"{"protocol":1,"op":"checkpoint_list"}"#);
        assert_eq!(listed["transaction"]["tx_id"], "tx-a", "{listed}");

        let committed = mutate(
            &mut app,
            r#"{"protocol":1,"op":"tx_commit","request_id":"tx-a-commit","document_id":{doc},"client_id":"tx-client","tx_id":"tx-a"}"#,
        );
        assert_eq!(committed["result"]["entries"], 1, "{committed}");

        // One undo takes both points back; redo brings both.
        let undone = mutate(
            &mut app,
            r#"{"protocol":1,"op":"undo","request_id":"u1","document_id":{doc},"client_id":"tx-client"}"#,
        );
        assert_eq!(undone["ok"], true, "{undone}");
        assert_eq!(count_type(&mut app, "Point"), 0);
        let redone = mutate(
            &mut app,
            r#"{"protocol":1,"op":"redo","request_id":"r1","document_id":{doc},"client_id":"tx-client"}"#,
        );
        assert_eq!(redone["ok"], true, "{redone}");
        assert_eq!(count_type(&mut app, "Point"), 2);

        // Rollback leaves no trace and restores the undo depth.
        let depth_before = app.tabs[app.active_tab].history.undo_stack.len();
        let began = mutate(
            &mut app,
            r#"{"protocol":1,"op":"tx_begin","request_id":"tx-c","document_id":{doc},"client_id":"tx-client"}"#,
        );
        assert_eq!(began["ok"], true, "{began}");
        let denied = mutate(
            &mut app,
            r#"{"protocol":1,"op":"undo","request_id":"u2","document_id":{doc},"client_id":"tx-client"}"#,
        );
        assert_eq!(
            denied["code"], "operation_not_allowed_in_transaction",
            "{denied}"
        );
        let created = mutate(&mut app, &point("p3", 20));
        assert_eq!(created["ok"], true, "{created}");
        assert_eq!(count_type(&mut app, "Point"), 3);
        let rolled = mutate(
            &mut app,
            r#"{"protocol":1,"op":"tx_rollback","request_id":"tx-c-rollback","document_id":{doc},"client_id":"tx-client","tx_id":"tx-c"}"#,
        );
        assert_eq!(rolled["result"]["rolled_back"], true, "{rolled}");
        assert_eq!(count_type(&mut app, "Point"), 2);
        assert_eq!(
            app.tabs[app.active_tab].history.undo_stack.len(),
            depth_before
        );
    }

    #[test]
    fn checkpoints_restore_along_the_undo_stream() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let saved = mutate(
            &mut app,
            r#"{"protocol":1,"op":"checkpoint_save","request_id":"cp1","document_id":{doc},"client_id":"tx-client","name":"base"}"#,
        );
        assert_eq!(saved["ok"], true, "{saved}");
        let created = mutate(
            &mut app,
            r#"{"protocol":1,"op":"entities_create","request_id":"p1","document_id":{doc},"client_id":"tx-client","entities":[{"type":"Point","location":[0,0]}]}"#,
        );
        assert_eq!(created["ok"], true, "{created}");
        assert_eq!(count_type(&mut app, "Point"), 1);

        let restored = mutate(
            &mut app,
            r#"{"protocol":1,"op":"checkpoint_restore","request_id":"cp2","document_id":{doc},"client_id":"tx-client","name":"base"}"#,
        );
        assert_eq!(restored["result"]["direction"], "undo", "{restored}");
        assert_eq!(count_type(&mut app, "Point"), 0);

        let listed = app.automation_op(r#"{"protocol":1,"op":"checkpoint_list"}"#);
        assert_eq!(listed["checkpoints"][0]["name"], "base", "{listed}");

        let discarded = mutate(
            &mut app,
            r#"{"protocol":1,"op":"checkpoint_discard","request_id":"cp3","document_id":{doc},"client_id":"tx-client","name":"base"}"#,
        );
        assert_eq!(discarded["ok"], true, "{discarded}");
        let missing = mutate(
            &mut app,
            r#"{"protocol":1,"op":"checkpoint_restore","request_id":"cp4","document_id":{doc},"client_id":"tx-client","name":"base"}"#,
        );
        assert_eq!(missing["code"], "checkpoint_not_found", "{missing}");
    }

    fn count_type(app: &mut OpenCADStudio, kind: &str) -> u64 {
        let q = app.automation_op(&format!(
            r#"{{"op":"query","type":"{kind}","detail":"summary"}}"#
        ));
        q["count"].as_u64().unwrap()
    }

    fn entities_set_core(app: &mut OpenCADStudio, request: Value) -> Value {
        match app.entities_set_for_test(&request) {
            Ok(result) => json!({"ok":true,"result":result}),
            Err(error) => error,
        }
    }

    fn add_common_test_line(
        app: &mut OpenCADStudio,
        color: document::types::Color,
    ) -> document::Handle {
        let mut entity = document::EntityType::Line(document::entities::Line::from_points(
            document::types::Vector3::new(0.0, 0.0, 0.0),
            document::types::Vector3::new(10.0, 0.0, 0.0),
        ));
        entity.common_mut().color = color;
        let i = app.active_tab;
        app.tabs[i].scene.add_entity(entity)
    }

    fn add_test_layer(app: &mut OpenCADStudio, name: &str) -> document::Handle {
        let i = app.active_tab;
        let document = &mut app.tabs[i].scene.session.document;
        let mut layer = document::tables::Layer::new(name);
        layer.handle = document.allocate_handle();
        let handle = layer.handle;
        document.layers.add(layer).unwrap();
        handle
    }

    fn add_test_linetype(app: &mut OpenCADStudio, name: &str) -> document::Handle {
        let i = app.active_tab;
        let document = &mut app.tabs[i].scene.session.document;
        if let Some(existing) = document.line_types.get(name) {
            return existing.handle;
        }
        let mut linetype = document::tables::LineType::new(name);
        linetype.handle = document.allocate_handle();
        let handle = linetype.handle;
        document.line_types.add(linetype).unwrap();
        handle
    }

    fn handle_text(handle: document::Handle) -> String {
        format!("{:X}", handle.value())
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn add_bulk_test_lines(
        app: &mut OpenCADStudio,
        count: usize,
        mut color: impl FnMut(usize) -> document::types::Color,
    ) -> Vec<document::Handle> {
        let entities = (0..count)
            .map(|index| {
                let x = index as f64 * 0.01;
                let mut entity = document::EntityType::Line(document::entities::Line::from_points(
                    document::types::Vector3::new(x, 0.0, 0.0),
                    document::types::Vector3::new(x + 0.005, 0.0, 0.0),
                ));
                entity.common_mut().color = color(index);
                entity
            })
            .collect();
        let i = app.active_tab;
        app.tabs[i].scene.add_entities(entities)
    }

    #[test]
    fn entities_create_builds_a_typed_batch_atomically() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let r = mutate(
            &mut app,
            r#"{"protocol":1,"op":"entities_create","request_id":"c1","document_id":{doc},"entities":[
                {"type":"Line","start":[0,0],"end":[10,0],"layer":"Walls"},
                {"type":"Circle","center":[5,5],"radius":2},
                {"type":"LwPolyline","vertices":[[0,0],[10,0],[10,10]],"closed":true},
                {"type":"Text","value":"PAGE-01","position":[1,1],"height":2.5},
                {"type":"Arc","center":[0,0],"radius":5,"start_angle_deg":0,"end_angle_deg":90}
            ]}"#,
        );
        assert_eq!(r["ok"], true, "{}", r["error"]);
        assert_eq!(r["result"]["created"], 5);
        assert_eq!(r["result"]["handles"].as_array().unwrap().len(), 5);
        assert_eq!(r["result"]["layers_created"], json!(["Walls"]));

        // The geometry landed exactly as specified (query reads it back).
        let q = app.automation_op(r#"{"op":"query","type":"Line","detail":"full"}"#);
        assert_eq!(q["entities"][0]["start"], json!([0.0, 0.0, 0.0]));
        assert_eq!(q["entities"][0]["end"], json!([10.0, 0.0, 0.0]));
        let q = app.automation_op(r#"{"op":"query","type":"Circle","detail":"full"}"#);
        assert_eq!(q["entities"][0]["radius"], 2.0);
        let q = app.automation_op(r#"{"op":"query","type":"Text","detail":"full"}"#);
        assert_eq!(q["entities"][0]["value"], "PAGE-01");
        let q = app.automation_op(r#"{"op":"query","type":"LwPolyline","detail":"full"}"#);
        assert_eq!(q["entities"][0]["vertices"].as_array().unwrap().len(), 3);
        // Arc angles are degrees on the wire, radians in the entity.
        let q = app.automation_op(r#"{"op":"query","type":"Arc","detail":"full"}"#);
        let start = q["entities"][0]["start_angle"].as_f64().unwrap();
        assert!(start.abs() < 1e-9);
        let end = q["entities"][0]["end_angle"].as_f64().unwrap();
        assert!((end - std::f64::consts::FRAC_PI_2).abs() < 1e-9);

        // The named layer was created and the entities live on it.
        let layers = app.automation_op(r#"{"op":"layers"}"#);
        let names: Vec<&str> = layers["layers"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|l| l["name"].as_str())
            .collect();
        assert!(names.contains(&"Walls"));

        // One undo step removes the whole batch.
        app.automation_op(r#"{"op":"undo"}"#);
        assert_eq!(app.automation_op(r#"{"op":"entities"}"#)["total"], 0);
    }

    #[test]
    fn entities_create_rejects_bad_definitions_without_committing() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let r = mutate(
            &mut app,
            r#"{"protocol":1,"op":"entities_create","request_id":"c2","document_id":{doc},"entities":[
                {"type":"Circle","center":[0,0],"radius":1},
                {"type":"Wedge","x":1}
            ]}"#,
        );
        assert_eq!(r["ok"], false);
        assert_eq!(r["code"], "unknown_entity_type");
        // All-or-nothing: the valid circle must not have been committed.
        assert_eq!(count_type(&mut app, "Circle"), 0);
        let r = mutate(
            &mut app,
            r#"{"protocol":1,"op":"entities_create","request_id":"c3","document_id":{doc},"entities":[
                {"type":"Text","value":"","position":[0,0]}
            ]}"#,
        );
        assert_eq!(r["ok"], false);
        assert_eq!(r["code"], "invalid_text");
    }

    #[test]
    fn entities_create_rejects_unknown_fields_and_degenerate_arcs() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);

        let old_field = mutate(
            &mut app,
            r#"{"protocol":1,"op":"entities_create","request_id":"d8-old","document_id":{doc},"entities":[{"type":"Arc","center":[0,0],"radius":5,"start_angle":0,"end_angle":90}]}"#,
        );
        assert_eq!(old_field["ok"], false, "{old_field}");
        assert_eq!(old_field["code"], "unknown_entity_field", "{old_field}");

        let missing_angle = mutate(
            &mut app,
            r#"{"protocol":1,"op":"entities_create","request_id":"d8-missing","document_id":{doc},"entities":[{"type":"Arc","center":[0,0],"radius":5,"end_angle_deg":90}]}"#,
        );
        assert_eq!(missing_angle["code"], "invalid_angle", "{missing_angle}");

        let zero_sweep = mutate(
            &mut app,
            r#"{"protocol":1,"op":"entities_create","request_id":"d8-zero","document_id":{doc},"entities":[{"type":"Arc","center":[0,0],"radius":5,"start_angle_deg":45,"end_angle_deg":45}]}"#,
        );
        assert_eq!(zero_sweep["code"], "invalid_sweep", "{zero_sweep}");

        let wrapped = mutate(
            &mut app,
            r#"{"protocol":1,"op":"entities_create","request_id":"d8-wrap","document_id":{doc},"entities":[{"type":"Arc","center":[0,0],"radius":5,"start_angle_deg":270,"end_angle_deg":90}]}"#,
        );
        assert_eq!(wrapped["ok"], true, "{wrapped}");
    }

    #[test]
    fn entities_create_validates_solid_corners_and_mtext_styles() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);

        let malformed = mutate(
            &mut app,
            r#"{"protocol":1,"op":"entities_create","request_id":"d8-solid-bad","document_id":{doc},"entities":[{"type":"Solid","corners":[[1,2,3],[11,2,3],[11,12,3],[1,12]]}]}"#,
        );
        assert_eq!(malformed["code"], "invalid_corners", "{malformed}");

        let triangle = mutate(
            &mut app,
            r#"{"protocol":1,"op":"entities_create","request_id":"d8-solid-good","document_id":{doc},"entities":[{"type":"Solid","corners":[[1,2,3],[11,2,3],[11,12,3]]}]}"#,
        );
        assert_eq!(triangle["ok"], true, "{triangle}");
        let solid = app.tabs[app.active_tab]
            .scene
            .session.document
            .entities()
            .find_map(|entity| match entity {
                document::EntityType::Solid(solid) => Some(solid),
                _ => None,
            })
            .expect("triangle solid");
        assert!(solid.is_triangle());
        assert_eq!(solid.third_corner, solid.fourth_corner);
        assert_eq!(solid.fourth_corner.z, 3.0);

        let bad_style = mutate(
            &mut app,
            r#"{"protocol":1,"op":"entities_create","request_id":"d8-style-bad","document_id":{doc},"entities":[{"type":"MText","value":"x","position":[0,0],"style":"NO_SUCH_STYLE"}]}"#,
        );
        assert_eq!(bad_style["code"], "invalid_text_style", "{bad_style}");
    }

    #[test]
    fn entities_create_mtext_accepts_existing_style() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        {
            let doc = &mut app.tabs[app.active_tab].scene.session.document;
            let mut style = document::tables::TextStyle::new("OCSM_GB");
            style.handle = doc.allocate_handle();
            doc.text_styles.add(style).unwrap();
        }
        let created = mutate(
            &mut app,
            r#"{"protocol":1,"op":"entities_create","request_id":"d8-style-ok","document_id":{doc},"entities":[{"type":"MText","value":"x","position":[0,0],"style":"OCSM_GB"}]}"#,
        );
        assert_eq!(created["ok"], true, "{created}");
    }

    #[test]
    fn entities_set_applies_mixed_fields_and_all_color_forms() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let wall_handle = add_test_layer(&mut app, "Walls");
        let dash_handle = add_test_linetype(&mut app, "DASHED");
        let first = add_common_test_line(&mut app, document::types::Color::Index(1));
        let second = add_common_test_line(&mut app, document::types::Color::Index(2));
        let i = app.active_tab;
        {
            let common = app.tabs[i]
                .scene
                .session.document
                .get_entity_mut(first)
                .unwrap()
                .common_mut();
            common.color_name = Some("BOOK$OLD".into());
            common.color_book_handle = Some(document::Handle::new(0xABCD));
        }
        let undo_before = app.tabs[i].history.undo_stack.len();
        let request = json!({
            "op":"entities_set",
            "request_id":"mixed-common-properties",
            "document_id":app.tabs[i].id,
            "revision":app.tabs[i].edit_revision,
            "geometry_revision":app.tabs[i].scene.epochs.geometry_epoch,
            "camera_revision":app.tabs[i].scene.epochs.camera_generation,
            "selection":[],
            "client_id":"test",
            "steps":[],
            "protocol":1,
            "session_id":"test-session",
            "token":"test-token",
            "active_only":false,
            // A batch transport may leave resolved binding metadata on the
            // dispatched step. It is transport data, not an editable field.
            "bindings":{"handles":{"step":0,"path":"/result/handles"}},
            "handles":[handle_text(first),handle_text(second)],
            "layer":"wAlLs",
            "color":{"Rgb":{"r":24,"g":0,"b":0}},
            "linetype":"dAsHeD",
            "linetype_scale":2.5,
            "invisible":true,
        });
        let result = entities_set_core(&mut app, request);
        assert_eq!(result["ok"], true, "{result}");
        assert_eq!(
            result["result"],
            json!({"requested":2,"written":2,"unchanged":0})
        );
        assert_eq!(app.tabs[i].history.undo_stack.len(), undo_before + 1);
        assert_eq!(
            app.tabs[i].history.undo_stack.last().unwrap().label(),
            "ENTITIESSET"
        );
        let layer_handle = app.tabs[i]
            .scene
            .session.document
            .get_entity(first)
            .unwrap()
            .common()
            .layer_handle;
        for handle in [first, second] {
            let common = app.tabs[i]
                .scene
                .session.document
                .get_entity(handle)
                .unwrap()
                .common();
            assert_eq!(common.layer, "Walls");
            assert_eq!(common.layer_handle, Some(wall_handle));
            assert_eq!(
                common.color,
                document::types::Color::Rgb { r: 24, g: 0, b: 0 }
            );
            assert_eq!(common.color_name, None);
            assert_eq!(common.color_book_handle, None);
            assert_eq!(common.linetype, "DASHED");
            assert_eq!(common.linetype_handle, Some(dash_handle));
            assert_eq!(common.linetype_scale, 2.5);
            assert!(common.invisible);
        }
        assert_eq!(layer_handle, Some(wall_handle));

        let color_cases = [
            (json!("ByLayer"), document::types::Color::ByLayer, 1),
            (json!("ByBlock"), document::types::Color::ByBlock, 1),
            (json!(0), document::types::Color::ByBlock, 0),
            (json!(1), document::types::Color::Index(1), 1),
            (json!(256), document::types::Color::ByLayer, 1),
            (json!({"Index":0}), document::types::Color::ByBlock, 1),
            (json!({"Index":256}), document::types::Color::ByLayer, 1),
            (json!({"Index":5}), document::types::Color::Index(5), 1),
            (
                json!({"Rgb":{"r":24,"g":0,"b":0}}),
                document::types::Color::Rgb { r: 24, g: 0, b: 0 },
                1,
            ),
            (
                json!({"rgb":[0,128,255]}),
                document::types::Color::Rgb {
                    r: 0,
                    g: 128,
                    b: 255,
                },
                1,
            ),
        ];
        for (color, expected, written) in color_cases {
            let result = entities_set_core(
                &mut app,
                json!({"handles":[handle_text(first)],"color":color}),
            );
            assert_eq!(result["ok"], true, "{result}");
            assert_eq!(result["result"]["written"], written);
            assert_eq!(result["result"]["unchanged"], 1 - written);
            let common = app.tabs[i]
                .scene
                .session.document
                .get_entity(first)
                .unwrap()
                .common();
            assert_eq!(common.color, expected);
            assert_eq!(common.color_name, None);
            assert_eq!(common.color_book_handle, None);
        }

        let by_block = entities_set_core(
            &mut app,
            json!({"handles":[handle_text(first)],"linetype":"byblock"}),
        );
        assert_eq!(by_block["result"]["written"], 1);
        let by_layer = entities_set_core(
            &mut app,
            json!({"handles":[handle_text(first)],"linetype":"BYLAYER"}),
        );
        assert_eq!(by_layer["result"]["written"], 1);
        let common = app.tabs[i]
            .scene
            .session.document
            .get_entity(first)
            .unwrap()
            .common();
        assert_eq!(common.linetype, "");
        assert_eq!(common.linetype_handle, None);
        let repeated = entities_set_core(
            &mut app,
            json!({"handles":[handle_text(first)],"linetype":"ByLayer","invisible":false}),
        );
        assert_eq!(repeated["result"]["written"], 1);
        assert!(
            !app.tabs[i]
                .scene
                .session.document
                .get_entity(first)
                .unwrap()
                .common()
                .invisible
        );
        let exact_false = entities_set_core(
            &mut app,
            json!({"handles":[handle_text(first)],"invisible":false}),
        );
        assert_eq!(exact_false["result"]["written"], 0);
        assert_eq!(exact_false["result"]["unchanged"], 1);
    }

    #[test]
    fn entities_set_rejects_bad_handle_unknown_field_and_locked_layer_atomically() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        add_test_layer(&mut app, "Walls");
        let locked_handle = add_test_layer(&mut app, "Locked");
        let first = add_common_test_line(&mut app, document::types::Color::ByLayer);
        let second = add_common_test_line(&mut app, document::types::Color::ByLayer);
        let i = app.active_tab;
        app.tabs[i].dirty = false;
        let first_before = app.tabs[i]
            .scene
            .session.document
            .get_entity(first)
            .unwrap()
            .clone();
        let second_before = app.tabs[i]
            .scene
            .session.document
            .get_entity(second)
            .unwrap()
            .clone();
        let undo_before = app.tabs[i].history.undo_stack.len();
        let revision_before = app.tabs[i].edit_revision;
        let geometry_before = app.tabs[i].scene.epochs.geometry_epoch;

        let missing = entities_set_core(
            &mut app,
            json!({"handles":[handle_text(first),"FFFFFFFFFFFFFFFF"],"color":1}),
        );
        assert_eq!(missing["ok"], false);
        assert_eq!(missing["code"], "entity_absent");
        let unknown = entities_set_core(
            &mut app,
            json!({"handles":[handle_text(first),handle_text(second)],"layer":"Walls","colour":1}),
        );
        assert_eq!(unknown["ok"], false);
        assert_eq!(unknown["code"], "unknown_entity_field");
        for handle in [first, second] {
            assert_eq!(
                app.tabs[i].scene.session.document.get_entity(handle).unwrap(),
                if handle == first {
                    &first_before
                } else {
                    &second_before
                }
            );
        }
        assert_eq!(app.tabs[i].history.undo_stack.len(), undo_before);
        assert_eq!(app.tabs[i].edit_revision, revision_before);
        assert_eq!(app.tabs[i].scene.epochs.geometry_epoch, geometry_before);
        assert!(!app.tabs[i].dirty);

        {
            let document = &mut app.tabs[i].scene.session.document;
            let common = document.get_entity_mut(second).unwrap().common_mut();
            common.layer = "Locked".into();
            common.layer_handle = Some(locked_handle);
            document.layers.get_mut("Locked").unwrap().flags.locked = true;
        }
        let second_locked = app.tabs[i]
            .scene
            .session.document
            .get_entity(second)
            .unwrap()
            .clone();
        let locked = entities_set_core(
            &mut app,
            json!({"handles":[handle_text(first),handle_text(second)],"layer":"Walls","color":3}),
        );
        assert_eq!(locked["ok"], false);
        assert_eq!(locked["code"], "layer_locked");
        assert_eq!(
            app.tabs[i].scene.session.document.get_entity(first).unwrap(),
            &first_before
        );
        assert_eq!(
            app.tabs[i].scene.session.document.get_entity(second).unwrap(),
            &second_locked
        );
        assert_eq!(app.tabs[i].history.undo_stack.len(), undo_before);
        assert_eq!(app.tabs[i].edit_revision, revision_before);
        assert_eq!(app.tabs[i].scene.epochs.geometry_epoch, geometry_before);
        assert!(!app.tabs[i].dirty);
    }

    #[test]
    fn entities_set_strictly_validates_values_without_writing() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let handle = add_common_test_line(&mut app, document::types::Color::ByLayer);
        let i = app.active_tab;
        app.tabs[i].dirty = false;
        let before = app.tabs[i]
            .scene
            .session.document
            .get_entity(handle)
            .unwrap()
            .clone();
        let undo_before = app.tabs[i].history.undo_stack.len();
        let geometry_before = app.tabs[i].scene.epochs.geometry_epoch;
        let text = handle_text(handle);
        let cases = [
            ("invalid_layer", json!({"layer":null})),
            ("invalid_color", json!({"color":null})),
            ("invalid_color", json!({"color":257})),
            ("invalid_color", json!({"color":{"Index":257}})),
            ("invalid_color", json!({"color":1.0})),
            ("invalid_color", json!({"color":{"Index":5,"extra":true}})),
            (
                "invalid_color",
                json!({"color":{"Rgb":{"r":1,"g":2,"b":3,"extra":0}}}),
            ),
            ("invalid_color", json!({"color":{"rgb":[1,2]}})),
            ("invalid_linetype", json!({"linetype":null})),
            ("invalid_linetype_scale", json!({"linetype_scale":0})),
            ("invalid_linetype_scale", json!({"linetype_scale":"1"})),
            ("invalid_invisible", json!({"invisible":null})),
            ("invalid_invisible", json!({"invisible":0})),
            ("invalid_label", json!({"color":1,"label":null})),
            ("invalid_label", json!({"color":1,"label":""})),
            ("layer_missing", json!({"layer":"NO_SUCH_LAYER"})),
            ("linetype_missing", json!({"linetype":"NO_SUCH_LINETYPE"})),
            ("unknown_entity_field", json!({"color":1,"stray":true})),
        ];
        for (code, patch) in cases {
            let mut request = json!({"op":"entities_set","handles":[text.clone()]});
            for (key, value) in patch.as_object().unwrap() {
                request[key.as_str()] = value.clone();
            }
            let result = entities_set_core(&mut app, request);
            assert_eq!(result["ok"], false, "{result}");
            assert_eq!(result["code"], code, "{result}");
            assert_eq!(
                app.tabs[i].scene.session.document.get_entity(handle).unwrap(),
                &before
            );
            assert_eq!(app.tabs[i].history.undo_stack.len(), undo_before);
            assert_eq!(app.tabs[i].scene.epochs.geometry_epoch, geometry_before);
            assert!(!app.tabs[i].dirty);
        }

        for (code, request) in [
            ("handles_required", json!({"handles":[],"color":1})),
            (
                "duplicate_handle",
                json!({"handles":[text.clone(),text.clone()],"color":1}),
            ),
            (
                "properties_required",
                json!({"handles":[text.clone()],"label":"label alone"}),
            ),
        ] {
            let result = entities_set_core(&mut app, request);
            assert_eq!(result["code"], code, "{result}");
            assert_eq!(
                app.tabs[i].scene.session.document.get_entity(handle).unwrap(),
                &before
            );
            assert_eq!(app.tabs[i].history.undo_stack.len(), undo_before);
            assert_eq!(app.tabs[i].scene.epochs.geometry_epoch, geometry_before);
            assert!(!app.tabs[i].dirty);
        }
    }

    #[test]
    fn entities_set_all_noop_and_repeated_request_leave_no_history_or_dirty_state() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let handle = add_common_test_line(&mut app, document::types::Color::ByLayer);
        let i = app.active_tab;
        app.tabs[i].dirty = false;
        let before = app.tabs[i]
            .scene
            .session.document
            .get_entity(handle)
            .unwrap()
            .clone();
        let undo_before = app.tabs[i].history.undo_stack.len();
        let redo_before = app.tabs[i].history.redo_stack.len();
        let revision_before = app.tabs[i].edit_revision;
        let geometry_before = app.tabs[i].scene.epochs.geometry_epoch;
        let request = json!({
            "op":"entities_set",
            "request_id":"replayed-noop",
            "handles":[handle_text(handle)],
            "color":"ByLayer",
        });
        let first = entities_set_core(&mut app, request.clone());
        let replay = entities_set_core(&mut app, request);
        for result in [first, replay] {
            assert_eq!(result["ok"], true, "{result}");
            assert_eq!(
                result["result"],
                json!({"requested":1,"written":0,"unchanged":1})
            );
        }
        assert_eq!(
            app.tabs[i].scene.session.document.get_entity(handle).unwrap(),
            &before
        );
        assert_eq!(app.tabs[i].history.undo_stack.len(), undo_before);
        assert_eq!(app.tabs[i].history.redo_stack.len(), redo_before);
        assert!(app.tabs[i].history.pending.is_none());
        assert_eq!(app.tabs[i].edit_revision, revision_before);
        assert_eq!(app.tabs[i].scene.epochs.geometry_epoch, geometry_before);
        assert!(!app.tabs[i].dirty);
    }

    #[test]
    fn entities_set_is_one_custom_labelled_undo_and_redo_step() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let handle = add_common_test_line(&mut app, document::types::Color::ByLayer);
        let i = app.active_tab;
        app.tabs[i].dirty = false;
        let undo_before = app.tabs[i].history.undo_stack.len();
        let result = entities_set_core(
            &mut app,
            json!({
                "handles":[handle_text(handle)],
                "color":{"Index":5},
                "invisible":true,
                "label":"Parcel cleanup",
            }),
        );
        assert_eq!(result["ok"], true, "{result}");
        assert_eq!(app.tabs[i].history.undo_stack.len(), undo_before + 1);
        assert_eq!(
            app.tabs[i].history.undo_stack.last().unwrap().label(),
            "Parcel cleanup"
        );
        assert!(app.tabs[i].dirty);

        app.undo_active_tab();
        let common = app.tabs[i]
            .scene
            .session.document
            .get_entity(handle)
            .unwrap()
            .common();
        assert_eq!(common.color, document::types::Color::ByLayer);
        assert!(!common.invisible);
        assert_eq!(app.tabs[i].history.undo_stack.len(), undo_before);
        assert_eq!(app.tabs[i].history.redo_stack.len(), 1);
        assert!(!app.tabs[i].dirty);

        app.redo_active_tab();
        let common = app.tabs[i]
            .scene
            .session.document
            .get_entity(handle)
            .unwrap()
            .common();
        assert_eq!(common.color, document::types::Color::Index(5));
        assert!(common.invisible);
        assert_eq!(app.tabs[i].history.undo_stack.len(), undo_before + 1);
        assert!(app.tabs[i].history.redo_stack.is_empty());
        assert!(app.tabs[i].dirty);
    }

    #[test]
    fn entities_set_protocol_envelope_replays_without_a_second_write() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let handle = add_common_test_line(&mut app, document::types::Color::ByLayer);
        let i = app.active_tab;
        let undo_before = app.tabs[i].history.undo_stack.len();
        let request = format!(
            r#"{{"protocol":1,"op":"entities_set","request_id":"entities-set-protocol","document_id":{{doc}},"handles":["{}"],"color":{{"Index":5}},"label":"Protocol cleanup"}}"#,
            handle_text(handle)
        );
        let first = mutate(&mut app, &request);
        assert_eq!(first["ok"], true, "{first}");
        assert_eq!(first["result"]["written"], 1);
        assert_eq!(app.tabs[i].history.undo_stack.len(), undo_before + 1);
        let replay = mutate(&mut app, &request);
        assert_eq!(replay, first);
        assert_eq!(app.tabs[i].history.undo_stack.len(), undo_before + 1);

        let changed = mutate(
            &mut app,
            &format!(
                r#"{{"protocol":1,"op":"entities_set","request_id":"entities-set-protocol","document_id":{{doc}},"handles":["{}"],"color":2}}"#,
                handle_text(handle)
            ),
        );
        assert_eq!(changed["code"], "request_id_reused");
        assert_eq!(
            app.tabs[i]
                .scene
                .session.document
                .get_entity(handle)
                .unwrap()
                .common()
                .color,
            document::types::Color::Index(5)
        );
        let missing = mutate(
            &mut app,
            &format!(
                r#"{{"protocol":1,"op":"entities_set","request_id":"entities-set-missing","document_id":{{doc}},"handles":["{}","FFFFFFFFFFFFFFFF"],"color":1}}"#,
                handle_text(handle)
            ),
        );
        assert_eq!(missing["code"], "entity_absent");
        assert_eq!(
            app.tabs[i]
                .scene
                .session.document
                .get_entity(handle)
                .unwrap()
                .common()
                .color,
            document::types::Color::Index(5)
        );
        assert_eq!(app.tabs[i].history.undo_stack.len(), undo_before + 1);
    }

    #[test]
    fn entities_set_preserves_construction_styling_and_refuses_plugin_owned_writes() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        add_test_layer(&mut app, "Walls");
        add_test_linetype(&mut app, "DASHED");
        let construction = add_common_test_line(&mut app, document::types::Color::ByLayer);
        let ordinary = add_common_test_line(&mut app, document::types::Color::ByLayer);
        let restricted = add_common_test_line(&mut app, document::types::Color::ByLayer);
        let i = app.active_tab;
        {
            let common = app.tabs[i]
                .scene
                .session.document
                .get_entity_mut(construction)
                .unwrap()
                .common_mut();
            let mut record = document::xdata::ExtendedDataRecord::new("OCS_BLOCK_CONSTRUCTION");
            record.add_value(document::xdata::XDataValue::Integer16(1));
            record.add_value(document::xdata::XDataValue::Integer16(0));
            common.extended_data.add_record(record);
            common.invisible = true;
        }
        app.tabs[i].dirty = false;
        let construction_before = app.tabs[i]
            .scene
            .session.document
            .get_entity(construction)
            .unwrap()
            .clone();
        let undo_before = app.tabs[i].history.undo_stack.len();
        let geometry_before = app.tabs[i].scene.epochs.geometry_epoch;
        let unchanged = entities_set_core(
            &mut app,
            json!({
                "handles":[handle_text(construction)],
                "layer":"Walls",
                "color":2,
                "linetype":"DASHED",
                "invisible":false,
            }),
        );
        assert_eq!(unchanged["result"]["written"], 0);
        assert_eq!(unchanged["result"]["unchanged"], 1);
        assert_eq!(
            app.tabs[i].scene.session.document.get_entity(construction).unwrap(),
            &construction_before
        );
        assert_eq!(app.tabs[i].history.undo_stack.len(), undo_before);
        assert_eq!(app.tabs[i].scene.epochs.geometry_epoch, geometry_before);
        assert!(!app.tabs[i].dirty);

        let ordinary_before = app.tabs[i]
            .scene
            .session.document
            .get_entity(ordinary)
            .unwrap()
            .clone();
        app.tabs[i]
            .scene
            .session.set_reference_only_membership(restricted, true);
        let reference = entities_set_core(
            &mut app,
            json!({"handles":[handle_text(ordinary),handle_text(restricted)],"color":4}),
        );
        assert_eq!(reference["code"], "reference_only");
        assert_eq!(
            app.tabs[i].scene.session.document.get_entity(ordinary).unwrap(),
            &ordinary_before
        );
        app.tabs[i]
            .scene
            .session.set_reference_only_membership(restricted, false);

        {
            let common = app.tabs[i]
                .scene
                .session.document
                .get_entity_mut(restricted)
                .unwrap()
                .common_mut();
            let mut stamp = document::xdata::ExtendedDataRecord::new("CVIFC-CLASS:LINE");
            stamp.add_value(document::xdata::XDataValue::Integer32(1));
            stamp.add_value(document::xdata::XDataValue::String(String::new()));
            stamp.add_value(document::xdata::XDataValue::Integer32(1));
            common.extended_data.add_record(stamp);
        }
        let native_disabled = entities_set_core(
            &mut app,
            json!({"handles":[handle_text(ordinary),handle_text(restricted)],"color":4}),
        );
        assert_eq!(native_disabled["code"], "native_edit_disabled");
        assert_eq!(
            app.tabs[i].scene.session.document.get_entity(ordinary).unwrap(),
            &ordinary_before
        );
        assert_eq!(app.tabs[i].history.undo_stack.len(), undo_before);
        assert_eq!(app.tabs[i].scene.epochs.geometry_epoch, geometry_before);
        assert!(!app.tabs[i].dirty);
    }

    #[test]
    fn entities_set_invalidates_an_arbitrary_block_member() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let line = add_common_test_line(&mut app, document::types::Color::ByLayer);
        let defined = mutate(
            &mut app,
            &format!(
                r#"{{"protocol":1,"op":"block_define","request_id":"set-block-member","document_id":{{doc}},"name":"SET_MEMBER","base":[0,0,0],"handles":["{}"]}}"#,
                handle_text(line)
            ),
        );
        assert_eq!(defined["ok"], true, "{defined}");
        let i = app.active_tab;
        // BLOCK_DEFINE moves the source into the definition and may allocate a
        // fresh member handle; address the stored member, not the erased source.
        let line = app.tabs[i]
            .scene
            .session.document
            .entities()
            .find_map(|entity| {
                matches!(entity, document::EntityType::Line(_)).then(|| entity.common().handle)
            })
            .expect("block member line");
        let member = handle_text(line);
        let geometry_before = app.tabs[i].scene.epochs.geometry_epoch;
        let result = entities_set_core(&mut app, json!({"handles":[member],"color":4}));
        assert_eq!(result["ok"], true, "{result}");
        assert_eq!(result["result"]["written"], 1);
        assert_eq!(
            app.tabs[i]
                .scene
                .session.document
                .get_entity(line)
                .unwrap()
                .common()
                .color,
            document::types::Color::Index(4)
        );
        // The edit invalidates the member and the INSERT that shows its block,
        // not the whole drawing.
        let insert = app.tabs[i]
            .scene
            .session.document
            .entities()
            .find_map(|entity| {
                matches!(entity, document::EntityType::Insert(_)).then(|| entity.common().handle)
            })
            .expect("block insert");
        let changes = app.tabs[i]
            .scene
            .replay_since(geometry_before)
            .expect("targeted block invalidation");
        assert!(
            changes.contains(&(line, crate::scene::ChangeKind::Modified)),
            "{changes:?}"
        );
        assert!(
            changes.contains(&(insert, crate::scene::ChangeKind::Modified)),
            "{changes:?}"
        );
        app.undo_active_tab();
        assert_eq!(
            app.tabs[i]
                .scene
                .session.document
                .get_entity(line)
                .unwrap()
                .common()
                .color,
            document::types::Color::ByLayer
        );
    }

    #[test]
    fn entities_set_invalidates_a_top_level_dimension_picture_with_undo() {
        use document::entities::{Dimension, DimensionLinear};
        use document::types::Vector3;

        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let mut linear =
            DimensionLinear::new(Vector3::new(0.0, 0.0, 0.0), Vector3::new(10.0, 0.0, 0.0));
        linear.definition_point = Vector3::new(0.0, 5.0, 0.0);
        linear.base.text_middle_point = Vector3::new(5.0, 5.0, 0.0);
        linear.base.block_name = "*D_TEST".into();
        let i = app.active_tab;
        let handle = app.tabs[i]
            .scene
            .add_entity(document::EntityType::Dimension(Box::new(
                Dimension::Linear(linear),
            )));
        app.tabs[i].dirty = false;
        let undo_before = app.tabs[i].history.undo_stack.len();

        let changed =
            entities_set_core(&mut app, json!({"handles":[handle_text(handle)],"color":4}));
        assert_eq!(changed["ok"], true, "{changed}");
        assert_eq!(changed["result"]["written"], 1);
        assert_eq!(app.tabs[i].history.undo_stack.len(), undo_before + 1);
        let Some(document::EntityType::Dimension(dimension)) =
            app.tabs[i].scene.session.document.get_entity(handle)
        else {
            panic!("dimension missing after entities_set");
        };
        assert_eq!(dimension.base().block_name, "");
        assert_eq!(
            dimension.base().common.color,
            document::types::Color::Index(4)
        );

        app.undo_active_tab();
        let Some(document::EntityType::Dimension(dimension)) =
            app.tabs[i].scene.session.document.get_entity(handle)
        else {
            panic!("dimension missing after undo");
        };
        assert_eq!(dimension.base().block_name, "*D_TEST");
        assert_eq!(
            dimension.base().common.color,
            document::types::Color::ByLayer
        );
        app.redo_active_tab();
        let Some(document::EntityType::Dimension(dimension)) =
            app.tabs[i].scene.session.document.get_entity(handle)
        else {
            panic!("dimension missing after redo");
        };
        assert_eq!(dimension.base().block_name, "");
        assert_eq!(
            dimension.base().common.color,
            document::types::Color::Index(4)
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn entities_set_moves_four_thousand_entities_in_one_call_and_one_undo() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let target_handle = add_test_layer(&mut app, "Bulk Target");
        let handles = add_bulk_test_lines(&mut app, 4_000, |_| document::types::Color::ByLayer);
        let i = app.active_tab;
        app.tabs[i].dirty = false;
        let undo_before = app.tabs[i].history.undo_stack.len();
        let redo_before = app.tabs[i].history.redo_stack.len();
        let handle_values: Vec<String> = handles.iter().copied().map(handle_text).collect();
        let result = entities_set_core(
            &mut app,
            json!({"handles":handle_values,"layer":"bUlK tArGeT"}),
        );
        assert_eq!(result["ok"], true, "{result}");
        assert_eq!(
            result["result"],
            json!({"requested":4_000,"written":4_000,"unchanged":0})
        );
        assert_eq!(app.tabs[i].history.undo_stack.len(), undo_before + 1);
        assert!(app.tabs[i].history.pending.is_none());
        assert!(app.tabs[i].dirty);
        assert!(handles.iter().all(|handle| {
            let common = app.tabs[i]
                .scene
                .session.document
                .get_entity(*handle)
                .unwrap()
                .common();
            common.layer == "Bulk Target" && common.layer_handle == Some(target_handle)
        }));

        app.undo_active_tab();
        assert_eq!(app.tabs[i].history.undo_stack.len(), undo_before);
        assert_eq!(app.tabs[i].history.redo_stack.len(), redo_before + 1);
        assert!(handles.iter().all(|handle| {
            app.tabs[i]
                .scene
                .session.document
                .get_entity(*handle)
                .unwrap()
                .common()
                .layer
                == "0"
        }));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn entities_set_resets_ten_thousand_colors_in_one_call_and_one_undo() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let handles = add_bulk_test_lines(&mut app, 10_000, |index| match index % 3 {
            0 => document::types::Color::Index(1),
            1 => document::types::Color::Rgb { r: 24, g: 0, b: 0 },
            _ => document::types::Color::Index(255),
        });
        let i = app.active_tab;
        app.tabs[i].dirty = false;
        let undo_before = app.tabs[i].history.undo_stack.len();
        let redo_before = app.tabs[i].history.redo_stack.len();
        let handle_values: Vec<String> = handles.iter().copied().map(handle_text).collect();
        let request = json!({"handles":handle_values,"color":"ByLayer"});
        let result = entities_set_core(&mut app, request.clone());
        assert_eq!(result["ok"], true, "{result}");
        assert_eq!(
            result["result"],
            json!({"requested":10_000,"written":10_000,"unchanged":0})
        );
        assert_eq!(app.tabs[i].history.undo_stack.len(), undo_before + 1);
        assert!(app.tabs[i].history.pending.is_none());
        assert!(app.tabs[i].dirty);
        assert!(handles.iter().all(|handle| {
            app.tabs[i]
                .scene
                .session.document
                .get_entity(*handle)
                .unwrap()
                .common()
                .color
                == document::types::Color::ByLayer
        }));

        let history_after_write = app.tabs[i].history.undo_stack.len();
        let geometry_after_write = app.tabs[i].scene.epochs.geometry_epoch;
        let replay = entities_set_core(&mut app, request);
        assert_eq!(
            replay["result"],
            json!({"requested":10_000,"written":0,"unchanged":10_000})
        );
        assert_eq!(app.tabs[i].history.undo_stack.len(), history_after_write);
        assert_eq!(app.tabs[i].scene.epochs.geometry_epoch, geometry_after_write);

        app.undo_active_tab();
        assert_eq!(app.tabs[i].history.undo_stack.len(), undo_before);
        assert_eq!(app.tabs[i].history.redo_stack.len(), redo_before + 1);
        assert!(handles.iter().all(|handle| {
            app.tabs[i]
                .scene
                .session.document
                .get_entity(*handle)
                .unwrap()
                .common()
                .color
                != document::types::Color::ByLayer
        }));
    }

    #[test]
    fn entities_delete_erases_by_handle_and_validates() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,10"}"#);
        app.automation_op(r#"{"op":"run","cmd":"CIRCLE 5,5 3"}"#);
        let q = app.automation_op(r#"{"op":"query","type":"Line","detail":"summary"}"#);
        let handle = q["entities"][0]["handle"].as_str().unwrap().to_owned();

        // A missing handle aborts the whole batch.
        let r = mutate(
            &mut app,
            &format!(
                r#"{{"protocol":1,"op":"entities_delete","request_id":"d0","document_id":{{doc}},"handles":["{handle}","FF"]}}"#
            ),
        );
        assert_eq!(r["ok"], false);
        assert_eq!(r["code"], "entity_absent");
        assert!(r["error"].as_str().unwrap().contains("FF"));
        assert_eq!(count_type(&mut app, "Line"), 1);

        let r = mutate(
            &mut app,
            &format!(
                r#"{{"protocol":1,"op":"entities_delete","request_id":"d1","document_id":{{doc}},"handles":["{handle}"]}}"#
            ),
        );
        assert_eq!(r["ok"], true, "{}", r["error"]);
        assert_eq!(r["result"]["erased"], 1);
        assert_eq!(count_type(&mut app, "Line"), 0);

        // Undo brings the line back.
        app.automation_op(r#"{"op":"undo"}"#);
        assert_eq!(count_type(&mut app, "Line"), 1);
    }

    #[test]
    fn entities_delete_counts_what_is_gone_and_lists_what_stays() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,10"}"#);
        let q = app.automation_op(r#"{"op":"query","type":"Line","detail":"summary"}"#);
        let handle = q["entities"][0]["handle"].as_str().unwrap().to_owned();
        let tab = app.active_tab;
        app.tabs[tab]
            .scene
            .session.document
            .layers
            .get_mut("0")
            .unwrap()
            .flags
            .locked = true;
        app.tabs[tab].dirty = false;

        // On a locked layer the line stays; listed twice, it is one object.
        let r = mutate(
            &mut app,
            &format!(
                r#"{{"protocol":1,"op":"entities_delete","request_id":"d0","document_id":{{doc}},"handles":["{handle}","{handle}"]}}"#
            ),
        );
        assert_eq!(r["ok"], true, "{}", r["error"]);
        assert_eq!(r["result"]["erased"], 0);
        assert_eq!(
            r["result"]["skipped"],
            json!([{ "handle": handle, "reason": "locked" }])
        );
        assert_eq!(count_type(&mut app, "Line"), 1);
        assert!(!app.tabs[tab].dirty, "nothing was erased");

        app.tabs[tab]
            .scene
            .session.document
            .layers
            .get_mut("0")
            .unwrap()
            .flags
            .locked = false;
        let r = mutate(
            &mut app,
            &format!(
                r#"{{"protocol":1,"op":"entities_delete","request_id":"d1","document_id":{{doc}},"handles":["{handle}","{handle}"]}}"#
            ),
        );
        assert_eq!(r["result"]["erased"], 1);
        assert_eq!(r["result"]["skipped"], json!([]));
        assert_eq!(count_type(&mut app, "Line"), 0);
    }

    #[test]
    fn entities_transform_moves_and_copies() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,0"}"#);
        let handle =
            app.automation_op(r#"{"op":"query","type":"Line","detail":"summary"}"#)["entities"][0]
                ["handle"]
                .as_str()
                .unwrap()
                .to_owned();

        let r = mutate(
            &mut app,
            &format!(
                r#"{{"protocol":1,"op":"entities_transform","request_id":"t1","document_id":{{doc}},"handles":["{handle}"],"action":"move","vector":[5,0]}}"#
            ),
        );
        assert_eq!(r["ok"], true, "{}", r["error"]);
        assert_eq!(r["result"]["affected"], 1);
        let q = app.automation_op(r#"{"op":"query","type":"Line","detail":"full"}"#);
        assert_eq!(q["entities"][0]["start"], json!([5.0, 0.0, 0.0]));

        let r = mutate(
            &mut app,
            &format!(
                r#"{{"protocol":1,"op":"entities_transform","request_id":"t2","document_id":{{doc}},"handles":["{handle}"],"action":"copy","vector":[0,10]}}"#
            ),
        );
        assert_eq!(r["result"]["created"].as_array().unwrap().len(), 1);
        assert_eq!(count_type(&mut app, "Line"), 2);
        let q = app.automation_op(r#"{"op":"query","type":"Line","detail":"full"}"#);
        let starts: Vec<(f64, f64)> = q["entities"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| {
                (
                    e["start"][0].as_f64().unwrap(),
                    e["start"][1].as_f64().unwrap(),
                )
            })
            .collect();
        assert!(starts.contains(&(5.0, 0.0)));
        assert!(starts.contains(&(5.0, 10.0)));
    }

    /// A reference is measured through its definition, so the read of a scaled
    /// and rotated one prints the box it actually draws rather than the
    /// insertion point. The definition spans `x 0..20, y 0..13` from its base
    /// point; ×2 about the origin makes it `x 0..40, y 0..26` and a further
    /// 90° counter-clockwise turn makes it `x -26..0, y 0..40`.
    #[test]
    fn a_transformed_reference_reads_the_box_it_draws() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 20,0"}"#);
        app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 0,13"}"#);
        let lines = app.automation_op(r#"{"op":"query","type":"Line","detail":"summary"}"#);
        let joined = lines["entities"]
            .as_array()
            .unwrap()
            .iter()
            .map(|entity| format!("\"{}\"", entity["handle"].as_str().unwrap()))
            .collect::<Vec<_>>()
            .join(",");
        let doc = app.automation_op(r#"{"protocol":1,"op":"state"}"#)["document_id"]
            .as_u64()
            .unwrap();
        let defined = app.automation_op(&format!(
            r#"{{"protocol":1,"op":"block_define","request_id":"rb1","document_id":{doc},"name":"READBOX","base":[0,0,0],"handles":[{joined}]}}"#
        ));
        assert_eq!(defined["ok"], true, "{defined}");
        let insert =
            app.automation_op(r#"{"op":"query","type":"Insert","detail":"summary"}"#)["entities"]
                [0]["handle"]
                .as_str()
                .unwrap()
                .to_owned();

        let scaled = mutate(
            &mut app,
            &format!(
                r#"{{"protocol":1,"op":"entities_transform","request_id":"rb2","document_id":{{doc}},"handles":["{insert}"],"action":"scale","center":[0,0],"factor":2}}"#
            ),
        );
        assert_eq!(scaled["ok"], true, "{scaled}");
        let turned = mutate(
            &mut app,
            &format!(
                r#"{{"protocol":1,"op":"entities_transform","request_id":"rb3","document_id":{{doc}},"handles":["{insert}"],"action":"rotate","center":[0,0],"angle_deg":90}}"#
            ),
        );
        assert_eq!(turned["ok"], true, "{turned}");

        let q = app.automation_op(r#"{"op":"query","type":"Insert","detail":"full"}"#);
        assert_eq!(q["count"], 1, "{q}");
        let close = |a: f64, b: f64| (a - b).abs() < 1e-6;
        let bounds = &q["entities"][0]["bounds"];
        let (min, max) = (&bounds["min"], &bounds["max"]);
        assert!(
            close(min[0].as_f64().unwrap(), -26.0),
            "the turned box starts at x -26: {bounds}"
        );
        assert!(close(min[1].as_f64().unwrap(), 0.0), "and y 0: {bounds}");
        assert!(
            close(max[0].as_f64().unwrap(), 0.0),
            "it ends at x 0: {bounds}"
        );
        assert!(close(max[1].as_f64().unwrap(), 40.0), "and y 40: {bounds}");
    }

    #[test]
    fn entities_transform_rotates_scales_and_mirrors() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        app.automation_op(r#"{"op":"run","cmd":"LINE 10,0 20,0"}"#);
        let handle =
            app.automation_op(r#"{"op":"query","type":"Line","detail":"summary"}"#)["entities"][0]
                ["handle"]
                .as_str()
                .unwrap()
                .to_owned();
        let close = |a: f64, b: f64| (a - b).abs() < 1e-6;

        // Rotate 90° CCW about the origin: (10,0)→(0,10), (20,0)→(0,20).
        mutate(
            &mut app,
            &format!(
                r#"{{"protocol":1,"op":"entities_transform","request_id":"t3","document_id":{{doc}},"handles":["{handle}"],"action":"rotate","center":[0,0],"angle_deg":90}}"#
            ),
        );
        let q = app.automation_op(r#"{"op":"query","type":"Line","detail":"full"}"#);
        assert!(close(q["entities"][0]["start"][0].as_f64().unwrap(), 0.0));
        assert!(close(q["entities"][0]["start"][1].as_f64().unwrap(), 10.0));
        assert!(close(q["entities"][0]["end"][1].as_f64().unwrap(), 20.0));

        // Scale ×2 about the origin: (0,10)→(0,20).
        mutate(
            &mut app,
            &format!(
                r#"{{"protocol":1,"op":"entities_transform","request_id":"t4","document_id":{{doc}},"handles":["{handle}"],"action":"scale","center":[0,0],"factor":2}}"#
            ),
        );
        let q = app.automation_op(r#"{"op":"query","type":"Line","detail":"full"}"#);
        assert!(close(q["entities"][0]["start"][1].as_f64().unwrap(), 20.0));

        // Mirror about the X axis, keeping the original as a copy.
        let r = mutate(
            &mut app,
            &format!(
                r#"{{"protocol":1,"op":"entities_transform","request_id":"t5","document_id":{{doc}},"handles":["{handle}"],"action":"mirror","axis":[[0,0],[10,0]],"copy":true}}"#
            ),
        );
        assert_eq!(r["result"]["created"].as_array().unwrap().len(), 1);
        assert_eq!(count_type(&mut app, "Line"), 2);
        let q = app.automation_op(r#"{"op":"query","type":"Line","detail":"full"}"#);
        let ys: Vec<f64> = q["entities"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["start"][1].as_f64().unwrap())
            .collect();
        assert!(ys.iter().any(|y| close(*y, 20.0)));
        assert!(ys.iter().any(|y| close(*y, -20.0)));

        // A degenerate mirror axis is rejected up front.
        let r = mutate(
            &mut app,
            &format!(
                r#"{{"protocol":1,"op":"entities_transform","request_id":"t6","document_id":{{doc}},"handles":["{handle}"],"action":"mirror","axis":[[0,0],[0,0]]}}"#
            ),
        );
        assert_eq!(r["ok"], false);
        assert_eq!(r["code"], "invalid_axis");
    }

    #[test]
    fn entities_transform_arrays_a_grid_of_copies() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        app.automation_op(r#"{"op":"run","cmd":"CIRCLE 0,0 1"}"#);
        let handle =
            app.automation_op(r#"{"op":"query","type":"Circle","detail":"summary"}"#)["entities"]
                [0]["handle"]
                .as_str()
                .unwrap()
                .to_owned();
        let r = mutate(
            &mut app,
            &format!(
                r#"{{"protocol":1,"op":"entities_transform","request_id":"t7","document_id":{{doc}},"handles":["{handle}"],"action":"array","rows":2,"columns":3,"row_spacing":10,"column_spacing":20}}"#
            ),
        );
        assert_eq!(r["ok"], true, "{}", r["error"]);
        // rows × columns − 1 copies join the original.
        assert_eq!(count_type(&mut app, "Circle"), 6);
        let q = app.automation_op(r#"{"op":"query","type":"Circle","detail":"full"}"#);
        let centers: Vec<(f64, f64)> = q["entities"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| {
                (
                    e["center"][0].as_f64().unwrap(),
                    e["center"][1].as_f64().unwrap(),
                )
            })
            .collect();
        assert!(centers.contains(&(40.0, 10.0))); // column 2 (0-based), row 1
        assert!(centers.contains(&(0.0, 0.0))); // original untouched
    }

    #[test]
    fn xdata_round_trips_with_implicit_regapp() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        app.automation_op(r#"{"op":"run","cmd":"CIRCLE 5,5 2"}"#);
        let handle =
            app.automation_op(r#"{"op":"query","type":"Circle","detail":"summary"}"#)["entities"]
                [0]["handle"]
                .as_str()
                .unwrap()
                .to_owned();

        let r = mutate(
            &mut app,
            &format!(
                r#"{{"protocol":1,"op":"xdata_set","request_id":"x1","document_id":{{doc}},"handles":["{handle}"],"app":"SPM","data":[{{"code":1000,"value":"PAGE-01"}},{{"code":1070,"value":7}},{{"code":1040,"value":1.5}}]}}"#
            ),
        );
        assert_eq!(r["ok"], true, "{}", r["error"]);
        assert_eq!(r["result"]["updated"], 1);

        // The APPID table entry was registered implicitly.
        let i = app.active_tab;
        assert!(app.tabs[i].scene.session.document.app_ids.contains("SPM"));

        // Read it back through the query path (no request_id needed).
        let q = app.automation_op(&format!(
            r#"{{"protocol":1,"op":"xdata_get","handles":["{handle}"],"app":"SPM"}}"#
        ));
        assert_eq!(q["ok"], true);
        let values = &q["items"][0]["xdata"]["SPM"];
        assert_eq!(values[0], "PAGE-01");
        assert_eq!(values[1], 7);
        assert_eq!(values[2], 1.5);

        // Another application's data is invisible under an app filter…
        let q = app.automation_op(&format!(
            r#"{{"protocol":1,"op":"xdata_get","handles":["{handle}"],"app":"OTHER"}}"#
        ));
        assert_eq!(q["items"][0]["xdata"].as_object().unwrap().len(), 0);

        // …and an empty data list removes the record.
        mutate(
            &mut app,
            &format!(
                r#"{{"protocol":1,"op":"xdata_set","request_id":"x2","document_id":{{doc}},"handles":["{handle}"],"app":"SPM","data":[]}}"#
            ),
        );
        let q = app.automation_op(&format!(
            r#"{{"protocol":1,"op":"xdata_get","handles":["{handle}"]}}"#
        ));
        assert_eq!(q["items"][0]["xdata"].as_object().unwrap().len(), 0);

        // Unsupported codes are refused before anything is written.
        let r = mutate(
            &mut app,
            &format!(
                r#"{{"protocol":1,"op":"xdata_set","request_id":"x3","document_id":{{doc}},"handles":["{handle}"],"app":"SPM","data":[{{"code":9999,"value":1}}]}}"#
            ),
        );
        assert_eq!(r["ok"], false);
        assert_eq!(r["code"], "invalid_xdata");
    }

    #[test]
    fn query_names_the_space_each_entity_is_drawn_in() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let _ = app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,0"}"#);
        let _ = app.automation_op(r#"{"op":"run","cmd":"LINE 20,0 30,0"}"#);
        let q = app.automation_op(r#"{"op":"query","type":"Line","detail":"summary"}"#);
        let handles: Vec<String> = q["entities"]
            .as_array()
            .unwrap()
            .iter()
            .map(|entity| entity["handle"].as_str().unwrap().to_string())
            .collect();
        assert_eq!(handles.len(), 2, "{q}");
        let r = mutate(
            &mut app,
            &format!(
                r#"{{"protocol":1,"op":"block_define","request_id":"sp1","document_id":{{doc}},"name":"SPACE_SRC","base":[0,0,0],"handles":["{}"]}}"#,
                handles[1]
            ),
        );
        assert_eq!(r["ok"], true, "{}", r["error"]);

        let i = app.active_tab;
        let record = |name: &str| {
            app.tabs[i]
                .scene
                .session.document
                .block_records
                .iter()
                .find(|record| record.name == name)
                .map(|record| record.handle.value())
                .unwrap_or_else(|| panic!("{name} is not defined"))
        };
        let model_space = record("*Model_Space");
        let definition = record("SPACE_SRC");

        let q = app.automation_op(r#"{"op":"query","type":"Line","detail":"summary"}"#);
        let entities = q["entities"].as_array().unwrap();
        let in_model = entities
            .iter()
            .find(|entity| entity["space"] == "*Model_Space")
            .unwrap_or_else(|| panic!("the model-space line is missing: {q}"));
        assert_eq!(in_model["handle"], handles[0].as_str(), "{in_model}");
        assert_eq!(in_model["owner"], format!("{model_space:X}"), "{in_model}");
        let in_definition = entities
            .iter()
            .find(|entity| entity["space"] == "SPACE_SRC")
            .unwrap_or_else(|| panic!("the definition's line is missing: {q}"));
        assert_eq!(
            in_definition["owner"],
            format!("{definition:X}"),
            "{in_definition}"
        );
        assert_ne!(
            in_definition["handle"],
            handles[1].as_str(),
            "{in_definition}"
        );
    }

    #[test]
    fn query_reports_the_constraints_that_reference_each_entity() {
        use crate::scene::parametric_constraints::{
            ConstraintKind, ParametricRef, ParametricScope,
        };

        let mut app = super::OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let _ = app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,0"}"#);
        let _ = app.automation_op(r#"{"op":"run","cmd":"LINE 0,5 10,5"}"#);
        let i = app.active_tab;
        let lines: Vec<document::Handle> = {
            let document = &app.tabs[i].scene.session.document;
            let mut lines: Vec<_> = document
                .entities()
                .filter(|entity| matches!(entity, document::EntityType::Line(_)))
                .map(|entity| entity.common().handle)
                .collect();
            lines.sort_by_key(|handle| handle.value());
            lines
        };
        let [first, second] = [lines[0], lines[1]];
        {
            let set = app.tabs[i]
                .scene
                .parametric_constraint_set_mut(ParametricScope::ModelSpace);
            set.add(
                ConstraintKind::Parallel,
                vec![ParametricRef::whole(first), ParametricRef::whole(second)],
                None,
            );
            set.add(
                ConstraintKind::Vertical,
                vec![ParametricRef::whole(second)],
                None,
            );
            set.constraints.last_mut().expect("just added").enabled = false;
        }
        let hex = |handle: document::Handle| format!("{:X}", handle.value());
        let parallel = json!([{
            "kind": "Parallel",
            "participants": [hex(first), hex(second)],
            "enabled": true,
            "conflict": null,
            "form": null
        }]);

        let q = app.automation_op(r#"{"op":"query","type":"Line","detail":"geometry"}"#);
        let entities = q["entities"].as_array().expect("query entities");
        let find = |handle: document::Handle| {
            entities
                .iter()
                .find(|entity| entity["handle"] == hex(handle).as_str())
                .unwrap_or_else(|| panic!("{} is missing from {q}", hex(handle)))
        };
        assert_eq!(find(first)["constraints"], parallel, "{}", find(first));
        assert_eq!(
            find(second)["constraints"],
            json!([
                {
                    "kind": "Parallel",
                    "participants": [hex(first), hex(second)],
                    "enabled": true,
                    "conflict": null,
                    "form": null
                },
                {
                    "kind": "Vertical",
                    "participants": [hex(second)],
                    "enabled": false,
                    "conflict": null,
                    "form": null
                }
            ]),
            "{}",
            find(second)
        );

        // The record stream is the read that found no association at all.
        let records = app.automation_op(r#"{"op":"records","collection":"entities"}"#);
        let records = records["records"].as_array().expect("entity records");
        let record = records
            .iter()
            .find(|record| record["handle"] == hex(first).as_str())
            .unwrap_or_else(|| panic!("{} is missing from the record stream", hex(first)));
        assert_eq!(record["constraints"], parallel, "{record}");

        // Summary detail is identity only; constraints start at geometry.
        let summary = app.automation_op(r#"{"op":"query","type":"Line","detail":"summary"}"#);
        for entity in summary["entities"].as_array().expect("summary entities") {
            assert!(entity.get("constraints").is_none(), "{entity}");
        }

        // A constraint naming the same entity twice still reports one
        // participant.
        app.tabs[i]
            .scene
            .parametric_constraint_set_mut(ParametricScope::ModelSpace)
            .add(
                ConstraintKind::Coincident,
                vec![ParametricRef::whole(first), ParametricRef::whole(first)],
                None,
            );
        let deduped = app.automation_op(r#"{"op":"query","type":"Line","detail":"geometry"}"#);
        let entry = deduped["entities"]
            .as_array()
            .expect("query entities")
            .iter()
            .find(|entity| entity["handle"] == hex(first).as_str())
            .expect("first line");
        assert_eq!(
            entry["constraints"],
            json!([
                {"kind": "Parallel", "participants": [hex(first), hex(second)], "enabled": true, "conflict": null, "form": null},
                {"kind": "Coincident", "participants": [hex(first)], "enabled": true, "conflict": null, "form": null}
            ]),
            "{entry}"
        );
    }

    /// A flagged constraint is named as such on the entity's constraint
    /// records, so the conflict badge has a read path that says which
    /// constraint disagrees and how.
    #[test]
    fn query_names_a_flagged_constraint_and_its_kind() {
        use crate::scene::parametric_constraints::{
            ConstraintKind, ParametricRef, ParametricScope,
        };

        let mut app = super::OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let _ = app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,3"}"#);
        let i = app.active_tab;
        let line = app.tabs[i]
            .scene
            .session.document
            .entities()
            .find(|entity| matches!(entity, document::EntityType::Line(_)))
            .map(|entity| entity.common().handle)
            .expect("the line");
        {
            let set = app.tabs[i]
                .scene
                .parametric_constraint_set_mut(ParametricScope::ModelSpace);
            set.add(
                ConstraintKind::Horizontal,
                vec![ParametricRef::whole(line)],
                None,
            );
            set.add(
                ConstraintKind::Horizontal,
                vec![ParametricRef::whole(line)],
                None,
            );
        }
        app.tabs[i]
            .scene
            .bump_entities(&[(line, crate::scene::ChangeKind::Modified)]);
        assert_eq!(
            app.tabs[i]
                .scene
                .parametric_constraint_set(ParametricScope::ModelSpace)
                .map(|set| set.conflicts.len())
                .unwrap_or(0),
            1,
            "the duplicate is flagged"
        );

        let q = app.automation_op(r#"{"op":"query","type":"Line","detail":"geometry"}"#);
        let constraints = q["entities"][0]["constraints"]
            .as_array()
            .expect("constraint records");
        assert_eq!(constraints.len(), 2, "{q}");
        assert!(
            constraints
                .iter()
                .all(|constraint| constraint["kind"] == "Horizontal"),
            "{q}"
        );
        assert_eq!(
            constraints
                .iter()
                .filter(|constraint| constraint["conflict"] == "Redundant")
                .count(),
            1,
            "the flagged duplicate is named, the other stays clear: {q}"
        );
        assert_eq!(
            constraints
                .iter()
                .filter(|constraint| constraint["conflict"].is_null())
                .count(),
            1,
            "{q}"
        );
    }

    #[test]
    fn block_define_creates_a_definition_with_an_insert() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,0"}"#);
        app.automation_op(r#"{"op":"run","cmd":"CIRCLE 5,0 2"}"#);
        let q = app.automation_op(r#"{"op":"query","detail":"summary"}"#);
        let handles: Vec<String> = q["entities"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| format!("\"{}\"", e["handle"].as_str().unwrap()))
            .collect();

        let r = mutate(
            &mut app,
            &format!(
                r#"{{"protocol":1,"op":"block_define","request_id":"b1","document_id":{{doc}},"name":"MARK","base":[0,0,0],"handles":[{}]}}"#,
                handles.join(",")
            ),
        );
        assert_eq!(r["ok"], true, "{}", r["error"]);
        let insert = r["result"]["insert"].as_str().unwrap().to_owned();
        assert_eq!(r["result"]["block"], "MARK");

        // The definition consumed the sources; one Insert stands in the model
        // (document-level queries still see the block-owned content, so the
        // meaningful check is the Insert plus the save/open round trip).
        assert_eq!(count_type(&mut app, "Insert"), 1);
        let q = app.automation_op(r#"{"op":"query","type":"Insert","detail":"full"}"#);
        assert_eq!(q["entities"][0]["block"], "MARK");
        assert_eq!(q["entities"][0]["handle"], insert.as_str());

        // The definition survives a save → open round trip.
        let path = std::env::temp_dir().join(format!("ocs_block_{}.dxf", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let p = path.to_string_lossy().replace('\\', "\\\\");
        assert_eq!(
            app.automation_op(&format!(r#"{{"op":"save","path":"{p}"}}"#))["ok"],
            true
        );
        assert_eq!(
            app.automation_op(&format!(r#"{{"op":"open","path":"{p}"}}"#))["ok"],
            true
        );
        assert_eq!(count_type(&mut app, "Insert"), 1);
        drop(app);
        let sidecar = path.with_file_name(format!(
            ".{}.ocs.lock",
            path.file_name().unwrap().to_string_lossy()
        ));
        let _ = std::fs::remove_file(sidecar);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn view_focus_requires_the_editor_window() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        app.automation_op(r#"{"op":"run","cmd":"CIRCLE 5,5 2"}"#);
        let handle =
            app.automation_op(r#"{"op":"query","type":"Circle","detail":"summary"}"#)["entities"]
                [0]["handle"]
                .as_str()
                .unwrap()
                .to_owned();
        let r = mutate(
            &mut app,
            &format!(
                r#"{{"protocol":1,"op":"view_focus","request_id":"v1","document_id":{{doc}},"handles":["{handle}"]}}"#
            ),
        );
        // Headless has no camera: the client gets a clear refusal.
        assert_eq!(r["ok"], false);
        assert_eq!(r["code"], "gui_required");
    }

    #[test]
    fn ucs_interactive_inline_args() {
        // `UCS Z 90` must drive the interactive UCS command step-by-step (option
        // "Z" then value "90") and rotate the active UCS 90° about Z. (#169)
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        app.automation_op(r#"{"op":"run","cmd":"UCS Z 90"}"#);
        let i = app.active_tab;
        let ucs = app.tabs[i]
            .active_ucs
            .as_ref()
            .expect("UCS Z 90 should set an active UCS");
        // 90° about Z sends the X axis (1,0,0) → (0,1,0).
        assert!(
            ucs.x_axis.x.abs() < 1e-6 && (ucs.x_axis.y - 1.0).abs() < 1e-6,
            "x_axis after UCS Z 90 = ({}, {})",
            ucs.x_axis.x,
            ucs.x_axis.y
        );
    }

    #[test]
    fn translated_and_rotated_ucs_resolves_absolute_relative_and_polar_input() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        app.automation_op(r#"{"op":"run","cmd":"UCS ORIGIN 100,200,300"}"#);
        app.automation_op(r#"{"op":"run","cmd":"UCS Z 90"}"#);
        app.automation_op(r#"{"op":"run","cmd":"LINE 2,3 @5<0"}"#);

        let line = app.tabs[app.active_tab]
            .scene
            .session.document
            .entities()
            .find_map(|entity| match entity {
                document::EntityType::Line(line) => Some(line),
                _ => None,
            })
            .expect("LINE should create one segment");
        let close = |a: f64, b: f64| (a - b).abs() < 1e-9;
        assert!(close(line.start.x, 97.0));
        assert!(close(line.start.y, 202.0));
        assert!(close(line.start.z, 300.0));
        assert!(close(line.end.x, 97.0));
        assert!(close(line.end.y, 207.0));
        assert!(close(line.end.z, 300.0));
    }

    #[test]
    fn tilted_ucs_places_planar_entities_with_the_plane_normal() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        app.automation_op(r#"{"op":"run","cmd":"UCS 3POINT 0,0,0 1,0,0 0,0,1"}"#);
        app.automation_op(r#"{"op":"run","cmd":"CIRCLE 2,3 1"}"#);

        let circle = app.tabs[app.active_tab]
            .scene
            .session.document
            .entities()
            .find_map(|entity| match entity {
                document::EntityType::Circle(circle) => Some(circle),
                _ => None,
            })
            .expect("CIRCLE should create one entity");
        let center = circle.center_wcs();
        let close = |a: f64, b: f64| (a - b).abs() < 1e-9;
        assert!(close(center.x, 2.0));
        assert!(close(center.y, 0.0));
        assert!(close(center.z, 3.0));
        assert!(close(circle.normal.x, 0.0));
        assert!(close(circle.normal.y, -1.0));
        assert!(close(circle.normal.z, 0.0));
    }

    #[test]
    fn msltscale_command_reads_and_writes_the_drawing_variable() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        assert!(app.tabs[i].scene.model_linetype_scaling());

        app.automation_op(r#"{"op":"run","cmd":"MSLTSCALE 0"}"#);
        assert!(!app.tabs[i].scene.model_linetype_scaling());
        assert_eq!(
            app.tabs[i].scene.session.document.drawing_variable("MSLTSCALE"),
            Some("0")
        );

        app.automation_op(r#"{"op":"run","cmd":"SETVAR MSLTSCALE 1"}"#);
        assert!(app.tabs[i].scene.model_linetype_scaling());

        // Anything else leaves it alone.
        app.automation_op(r#"{"op":"run","cmd":"MSLTSCALE 2"}"#);
        assert!(app.tabs[i].scene.model_linetype_scaling());
        assert!(
            app.tabs[i].active_cmd.is_none(),
            "command must have finished"
        );
    }

    #[test]
    fn value_prompt_commands_inline_args() {
        // A single-value setting command entered with its value on one line
        // drives the interactive front-end (start + value step) and applies via
        // the inline handler. (F4)
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        app.automation_op(r#"{"op":"run","cmd":"PDMODE 3"}"#);
        app.automation_op(r#"{"op":"run","cmd":"LTSCALE 2.5"}"#);
        let i = app.active_tab;
        let h = &app.tabs[i].scene.session.document.header;
        assert_eq!(h.point_display_mode, 3, "PDMODE 3 should set point mode");
        assert!(
            (h.linetype_scale - 2.5).abs() < 1e-9,
            "LTSCALE 2.5 should set scale, got {}",
            h.linetype_scale
        );
        // No command should be left dangling.
        assert!(
            app.tabs[i].active_cmd.is_none(),
            "command must have finished"
        );
    }

    #[test]
    fn rotate_by_typed_angle_after_center() {
        // ROTATE: after picking the centre, typing the angle directly must
        // rotate the selection (the reference point is optional, as the prompt
        // says). Before the fix this did nothing and the command cancelled, so
        // the objects never rotated. Regression for #159.
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,0"}"#);
        app.automation_op(r#"{"op":"select","type":"Line"}"#);
        // Centre (0,0) then 90° — no reference point.
        app.automation_op(r#"{"op":"run","cmd":"ROTATE 0,0 90"}"#);
        let q = app.automation_op(r#"{"op":"query","type":"Line"}"#);
        assert_eq!(q["count"], 1, "the line must survive the rotate");
        let ex = q["entities"][0]["end"][0].as_f64().unwrap();
        let ey = q["entities"][0]["end"][1].as_f64().unwrap();
        // (10,0) rotated 90° about the origin → (0,10).
        assert!(
            ex.abs() < 1e-3 && (ey - 10.0).abs() < 1e-3,
            "line end after ROTATE 90 = ({ex}, {ey})"
        );
    }

    #[test]
    fn start_page_runs_tools_that_need_no_drawing_but_still_refuses_the_rest() {
        // App-wide commands remain available on the welcome page; drawing
        // commands and scene tools do not. (#388, #389)
        use crate::app::Message;
        use crate::modules::ModuleEvent;
        use crate::ui::command_line::EntryKind;

        // Fresh app = welcome tab, no drawing.
        let mut app = OpenCADStudio::new_for_test();
        assert!(
            app.tabs[app.active_tab].is_start,
            "test needs the welcome tab"
        );

        // ABOUT schedules its modal; it must pass the welcome-page gate.
        let start = app.command_line.history.len();
        let _ = app.update(Message::Ribbon(RibbonMsg::ToolClick {
            tool_id: "ABOUT".to_string(),
            event: ModuleEvent::Command("ABOUT".to_string()),
        }));
        assert_eq!(
            app.command_line.history.len(),
            start,
            "ABOUT must not be refused on the welcome page"
        );

        // …but a tool that does need a drawing is still turned away (#299).
        let start = app.command_line.history.len();
        let _ = app.update(Message::Ribbon(RibbonMsg::ToolClick {
            tool_id: "LINE".to_string(),
            event: ModuleEvent::Command("LINE".to_string()),
        }));
        let refusal = &app.command_line.history[start..];
        assert_eq!(refusal.len(), 1, "LINE must emit one refusal");
        assert_eq!(refusal[0].kind, EntryKind::Error);
        assert!(
            app.tabs[app.active_tab].active_cmd.is_none(),
            "LINE must not have started"
        );

        // A non-command tool event touches the scene, so it stays inert too.
        let start = app.command_line.history.len();
        let _ = app.update(Message::Ribbon(RibbonMsg::ToolClick {
            tool_id: "LAYERS".to_string(),
            event: ModuleEvent::ToggleLayers,
        }));
        let refusal = &app.command_line.history[start..];
        assert_eq!(refusal.len(), 1, "scene tools must emit one refusal");
        assert_eq!(refusal[0].kind, EntryKind::Info);

        // Check link commands in source without launching them.
        let dispatch_src = include_str!("commands/mod.rs");
        // Extract the `start_allowed` match body.
        let gate = dispatch_src
            .split("pub fn start_allowed")
            .nth(1)
            .and_then(|s| s.split('}').next())
            .expect("the start_allowed gate moved — re-point this test");
        // Welcome-page links plus app-wide configuration commands.
        let standalone = [
            "DONATE",
            "REPORT",
            "WEBVERSION",
            "ABOUT",
            "CHANGELOG",
            "CUI",
            "ALIASEDIT",
        ];
        for cmd in standalone {
            assert!(
                gate.contains(&format!("\"{cmd}\"")),
                "{cmd} needs no drawing but is missing from dispatch's standalone \
                 list, so it is refused on the welcome page"
            );
        }
        // Every allowed command needs a dispatch arm or a registration.
        let view_src = include_str!("commands/view.rs");
        for cmd in standalone {
            assert!(
                view_src.contains(&format!("\"{cmd}\" =>"))
                    || view_src.contains(&format!("\"{cmd}\" |"))
                    || view_src.contains(&format!("\"{cmd}\"]"))
                    || view_src.contains(&format!("\"{cmd}\", ")),
                "{cmd} has no dispatch arm or registration"
            );
        }
    }

    #[test]
    fn lasso_press_drag_selects() {
        use crate::app::Message;
        for (add, rect) in [(true, false), (true, true), (false, false), (false, true)] {
            let mut app = OpenCADStudio::new_for_test();
            app.automation_op(r#"{"op":"new"}"#);
            let i = app.active_tab;
            app.prefs.pick_add = add;
            app.pick_drag_mode = if rect { 1 } else { 2 };
            app.prefs.pick_auto = if rect { 1 } else { 5 };
            let _ = app.run_command_line("LINE 0,0 10,10");
            app.tabs[i].scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
            let _ = app.run_command_line("ZOOM EXTENTS");
            // Extents leave a 3-pixel border, so the window paths run 1 px
            // inside the view edge to enclose the line.
            // Both directions. Crossing = a right → left diagonal sweep (the
            // freeform path may be degenerate — crossing counts hits).
            // Window = a left → right perimeter walk so the freeform ring
            // actually ENCLOSES the line (a diagonal has no area).
            let path: Vec<(f32, f32)> = if !add && rect {
                // Rectangle window: a simple left → right diagonal spans it.
                (0..=10)
                    .map(|k| {
                        let t = k as f32 / 10.0;
                        (1.0 + t * 798.0, 1.0 + t * 598.0)
                    })
                    .collect()
            } else if add {
                let (sx, sy, ex, ey) = (799.0f32, 599.0f32, 1.0f32, 1.0f32);
                (0..=10)
                    .map(|k| {
                        let t = k as f32 / 10.0;
                        (sx + t * (ex - sx), sy + t * (ey - sy))
                    })
                    .collect()
            } else {
                vec![
                    (1.0, 1.0),
                    (400.0, 1.0),
                    (799.0, 1.0),
                    (799.0, 300.0),
                    (799.0, 599.0),
                    (400.0, 599.0),
                    (1.0, 599.0),
                    (1.0, 300.0),
                ]
            };
            let _ = app.update(Message::Viewport(ViewportMsg::Move(iced::Point::new(
                path[0].0, path[0].1,
            ))));
            let _ = app.update(Message::Viewport(ViewportMsg::LeftPress));
            // An intentional hold-to-lasso: a fast click and move alone must
            // not start a lasso while a click can also arm a window.
            let held_since = iced::time::Instant::now() - std::time::Duration::from_millis(260);
            app.tabs[i]
                .scene
                .selection
                .borrow_mut()
                .input
                .left_press_time = Some(held_since);
            for &(x, y) in &path {
                // A slow machine holds moves back while one is answered.
                app.pointer_pulses.move_pass_due = None;
                let _ = app.update(Message::Viewport(ViewportMsg::Move(iced::Point::new(x, y))));
            }
            {
                let sel = app.tabs[i].scene.selection.borrow();
                assert!(
                    sel.input.left_dragging,
                    "drag must start (add={add} rect={rect})"
                );
                if rect {
                    // Rectangle mode drives the box machinery, not the lasso.
                    assert!(
                        sel.gesture.box_anchor.is_some()
                            && sel.gesture.box_current.is_some()
                            && !sel.gesture.poly_active,
                        "rect marquee must arm the box (add={add})"
                    );
                } else {
                    assert!(sel.gesture.poly_active, "lasso must start (add={add})");
                    assert!(
                        sel.gesture.poly_points.len() >= 3,
                        "lasso points (add={add})"
                    );
                }
            }
            let _ = app.update(Message::Viewport(ViewportMsg::LeftRelease));
            assert!(
                !app.tabs[i].scene.session.selection_set.selected.is_empty(),
                "marquee must select the line (add={add} rect={rect})"
            );
        }
    }

    #[test]
    fn click_only_mode_arms_a_box_at_the_actual_press_location() {
        use crate::app::Message;

        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        app.pick_drag_mode = 0;
        app.tabs[i].scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);

        let pressed = iced::Point::new(100.0, 180.0);
        let moved = iced::Point::new(450.0, 350.0);
        let _ = app.update(Message::Viewport(ViewportMsg::Move(pressed)));
        let _ = app.update(Message::Viewport(ViewportMsg::LeftPress));
        let _ = app.update(Message::Viewport(ViewportMsg::Move(moved)));
        {
            let sel = app.tabs[i].scene.selection.borrow();
            assert!(
                !sel.input.left_dragging,
                "the click-only mode keeps the press classified as a click"
            );
            assert!(!sel.gesture.poly_active, "the lasso must not arm");
        }
        let _ = app.update(Message::Viewport(ViewportMsg::LeftRelease));
        let sel = app.tabs[i].scene.selection.borrow();
        assert_eq!(sel.gesture.box_anchor, Some(pressed));
        assert!(!sel.gesture.poly_active);
    }

    #[test]
    fn pickadd_command_flips_flag() {
        let mut app = OpenCADStudio::new_for_test();
        // The Start tab blocks drawing commands — open a drawing first.
        app.automation_op(r#"{"op":"new"}"#);
        // The boot path may have restored a persisted value — normalize.
        app.prefs.pick_add = true;
        app.pick_drag_mode = 0;
        let _ = app.run_command_line("PICKADD 0");
        assert!(!app.prefs.pick_add, "PICKADD 0 must switch to replace mode");
        let _ = app.run_command_line("PICKADD 1");
        assert!(app.prefs.pick_add);
        let _ = app.run_command_line("PICKDRAG");
        assert_eq!(app.pending.pending_setvar.as_deref(), Some("PICKDRAG"));
        app.command_line.input = "1".into();
        let _ = app.update(crate::app::Message::CommandLine(crate::ui::command_line::CommandLineMsg::Submit));
        assert_eq!(app.pick_drag_mode, 1);
    }

    #[test]
    fn matchprop_uses_single_preselected_source_for_successive_destinations() {
        use crate::command::StepInput;
        use document::{EntityType, entities::Line, types::Vector3};

        for command in ["MA", "MATCHPROP"] {
            let mut app = OpenCADStudio::new_for_test();
            app.automation_op(r#"{"op":"new"}"#);
            let i = app.active_tab;
            let handles: Vec<_> = (0..3)
                .map(|n| {
                    let mut line = Line::new();
                    line.start = Vector3::new(n as f64 * 30.0, 0.0, 0.0);
                    line.end = Vector3::new(n as f64 * 30.0 + 20.0, 10.0, 0.0);
                    line.common.linetype_scale = if n == 0 { 2.5 } else { 1.0 };
                    app.tabs[i].scene.add_entity(EntityType::Line(line))
                })
                .collect();
            let source = handles[0];
            app.tabs[i].scene.select_entity(source, true);

            let _ = app.run_command_line(command);
            let cmd = app.tabs[i]
                .active_cmd
                .as_ref()
                .expect("MATCHPROP must start");
            assert!(
                !cmd.needs_entity_pick(),
                "preselection must supply the source"
            );
            assert!(cmd.selection_gathering().map_or(false, |cap| cap.is_selection_gathering()), "must ask for destinations");
            assert!(app.tabs[i].scene.session.selection_set.selected.is_empty());
            assert!(
                !app.tabs[i].scene.previews.preview_wires.is_empty(),
                "source must glow"
            );
            assert_eq!(
                app.tabs[i]
                    .scene
                    .session.document
                    .get_entity(handles[1])
                    .unwrap()
                    .common()
                    .linetype_scale,
                1.0,
                "starting the command must not modify destinations"
            );

            for &destination in &handles[1..] {
                let _ = app.feed_command(StepInput::SelectionComplete(vec![destination]));
                assert_eq!(
                    app.tabs[i]
                        .scene
                        .session.document
                        .get_entity(destination)
                        .unwrap()
                        .common()
                        .linetype_scale,
                    2.5,
                    "destination must take the preselected source's properties"
                );
                assert!(
                    app.tabs[i].active_cmd.is_some(),
                    "must accept more destinations"
                );
            }
            let _ = app.feed_command(StepInput::Enter);
            assert!(app.tabs[i].active_cmd.is_none(), "Enter must end MATCHPROP");

            app.automation_op(r#"{"op":"undo"}"#);
            assert_eq!(
                app.tabs[i]
                    .scene
                    .session.document
                    .get_entity(handles[2])
                    .unwrap()
                    .common()
                    .linetype_scale,
                1.0,
                "undo must restore the last destination"
            );
            app.automation_op(r#"{"op":"redo"}"#);
            assert_eq!(
                app.tabs[i]
                    .scene
                    .session.document
                    .get_entity(handles[2])
                    .unwrap()
                    .common()
                    .linetype_scale,
                2.5
            );
            assert_eq!(
                app.tabs[i]
                    .scene
                    .session.document
                    .get_entity(source)
                    .unwrap()
                    .common()
                    .linetype_scale,
                2.5,
                "the source must remain unchanged"
            );
        }
    }

    #[test]
    fn matchprop_requests_source_without_a_single_preselected_object() {
        use crate::command::StepInput;
        use document::{EntityType, entities::Line};

        for preselect in [false, true] {
            let mut app = OpenCADStudio::new_for_test();
            app.automation_op(r#"{"op":"new"}"#);
            let i = app.active_tab;
            let handles: Vec<_> = [2.5, 4.0, 1.0]
                .into_iter()
                .map(|scale| {
                    let mut line = Line::new();
                    line.common.linetype_scale = scale;
                    app.tabs[i].scene.add_entity(EntityType::Line(line))
                })
                .collect();
            if preselect {
                app.tabs[i].scene.select_entities(&handles[..2]);
            }

            let _ = app.run_command_line("MA");
            let cmd = app.tabs[i]
                .active_cmd
                .as_ref()
                .expect("MATCHPROP must start");
            assert!(
                cmd.needs_entity_pick(),
                "must ask for an unambiguous source"
            );
            assert!(!cmd.selection_gathering().map_or(false, |cap| cap.is_selection_gathering()));
            assert!(app.tabs[i].scene.session.selection_set.selected.is_empty());

            let _ = app.feed_command(StepInput::EntityPick(handles[1], glam::DVec3::ZERO));
            let _ = app.feed_command(StepInput::SelectionComplete(vec![handles[2]]));
            assert_eq!(
                app.tabs[i]
                    .scene
                    .session.document
                    .get_entity(handles[2])
                    .unwrap()
                    .common()
                    .linetype_scale,
                4.0,
                "the explicitly picked source must supply the properties"
            );
            let _ = app.feed_command(StepInput::Escape);
            assert!(
                app.tabs[i].active_cmd.is_none(),
                "Escape must end MATCHPROP"
            );
        }
    }

    #[test]
    fn matchprop_matches_text_style_and_height() {
        // MATCHPROP between text objects must carry the text-specific
        // properties (style, height) to TEXT and MTEXT destinations, not just
        // the generic layer/color/linetype set. Regression for #361.
        use crate::command::StepInput;
        use document::{EntityType, MText, Text};

        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;

        let mut src = Text::new();
        src.value = "SRC".into();
        src.height = 5.0;
        src.style = "BIG".into();
        let src_h = app.tabs[i].scene.add_entity(EntityType::Text(Box::new(src)));

        let mut dst_text = Text::new();
        dst_text.value = "DST".into();
        dst_text.height = 1.0;
        let dst_text_h = app.tabs[i].scene.add_entity(EntityType::Text(Box::new(dst_text)));

        let mut dst_mtext = MText::new();
        dst_mtext.value = "DSTM".into();
        dst_mtext.height = 2.0;
        let dst_mtext_h = app.tabs[i]
            .scene
            .add_entity(EntityType::MText(Box::new(dst_mtext)));

        // Drive the interactive command exactly as the viewport does:
        // phase 1 source pick, phase 2 destination selection.
        let _ = app.run_command_line("MATCHPROP");
        assert!(app.tabs[i].active_cmd.is_some(), "MATCHPROP must start");
        let _ = app.feed_command(StepInput::EntityPick(src_h, glam::DVec3::ZERO));
        let _ = app.feed_command(StepInput::SelectionComplete(vec![dst_text_h, dst_mtext_h]));

        let doc = &app.tabs[i].scene.session.document;
        match doc.get_entity(dst_text_h) {
            Some(EntityType::Text(t)) => {
                assert_eq!(t.style, "BIG", "TEXT destination must take source style");
                assert!(
                    (t.height - 5.0).abs() < 1e-9,
                    "TEXT destination must take source height, got {}",
                    t.height
                );
            }
            other => panic!("dest TEXT missing: {other:?}"),
        }
        match doc.get_entity(dst_mtext_h) {
            Some(EntityType::MText(m)) => {
                assert_eq!(m.style, "BIG", "MTEXT destination must take source style");
                assert!(
                    (m.height - 5.0).abs() < 1e-9,
                    "MTEXT destination must take source height, got {}",
                    m.height
                );
            }
            other => panic!("dest MTEXT missing: {other:?}"),
        }
    }

    #[test]
    fn matchprop_matches_text_justification_without_moving_the_text() {
        // Finding 197: MATCHPROP carries a TEXT's alignment (72/73) and an
        // MTEXT's attachment point (71) to the targets, re-anchored so the
        // drawn glyphs stay where they were.
        use crate::command::StepInput;
        use document::entities::{
            AttachmentPoint, TextHorizontalAlignment as HA, TextVerticalAlignment as VA,
        };
        use document::types::Vector3;
        use document::{EntityType, MText, Text};

        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;

        let mut src_text = Text::new();
        src_text.value = "SRC".into();
        src_text.height = 2.5;
        src_text.horizontal_alignment = HA::Center;
        src_text.vertical_alignment = VA::Middle;
        src_text.alignment_point = Some(Vector3::new(0.0, 0.0, 0.0));
        let src_text_h = app.tabs[i].scene.add_entity(EntityType::Text(Box::new(src_text)));
        let mut dst_text = Text::new();
        dst_text.value = "Target".into();
        dst_text.height = 2.5;
        dst_text.insertion_point = Vector3::new(10.0, 20.0, 0.0);
        let dst_text_h = app.tabs[i].scene.add_entity(EntityType::Text(Box::new(dst_text)));

        let mut src_mtext = MText::new();
        src_mtext.value = "SRC".into();
        src_mtext.height = 2.5;
        src_mtext.attachment_point = AttachmentPoint::MiddleCenter;
        let src_mtext_h = app.tabs[i]
            .scene
            .add_entity(EntityType::MText(Box::new(src_mtext)));
        let mut dst_mtext = MText::new();
        dst_mtext.value = "Two\\Plines".into();
        dst_mtext.height = 2.5;
        dst_mtext.attachment_point = AttachmentPoint::TopLeft;
        dst_mtext.insertion_point = Vector3::new(30.0, 40.0, 0.0);
        let dst_mtext_h = app.tabs[i]
            .scene
            .add_entity(EntityType::MText(Box::new(dst_mtext)));

        // The box the glyphs occupy (JUSTIFYTEXT's own measure): its top
        // left and bottom right corners in the drawing.
        let drawn = |app: &mut OpenCADStudio, h| {
            use crate::modules::annotate::text_edit::{Justify, TextFrame};
            let doc = &app.tabs[i].scene.session.document;
            let frame = TextFrame::of(doc.get_entity(h).expect("text"), doc).expect("frame");
            (frame.anchor(Justify::TL), frame.anchor(Justify::BR))
        };
        let close = |a: ([f64; 2], [f64; 2]), b: ([f64; 2], [f64; 2])| {
            [
                a.0[0] - b.0[0],
                a.0[1] - b.0[1],
                a.1[0] - b.1[0],
                a.1[1] - b.1[1],
            ]
            .iter()
            .all(|d| d.abs() < 1e-6)
        };
        let text_before = drawn(&mut app, dst_text_h);
        let mtext_before = drawn(&mut app, dst_mtext_h);

        for (src_h, dst_h) in [(src_text_h, dst_text_h), (src_mtext_h, dst_mtext_h)] {
            let _ = app.run_command_line("MATCHPROP");
            assert!(app.tabs[i].active_cmd.is_some(), "MATCHPROP must start");
            let _ = app.feed_command(StepInput::EntityPick(src_h, glam::DVec3::ZERO));
            let _ = app.feed_command(StepInput::SelectionComplete(vec![dst_h]));
            app.tabs[i].active_cmd = None;
        }

        match app.tabs[i].scene.session.document.get_entity(dst_text_h) {
            Some(EntityType::Text(t)) => assert_eq!(
                (t.horizontal_alignment, t.vertical_alignment),
                (HA::Center, VA::Middle),
                "TEXT target must take the source's middle-centre alignment"
            ),
            other => panic!("dest TEXT missing: {other:?}"),
        }
        match app.tabs[i].scene.session.document.get_entity(dst_mtext_h) {
            Some(EntityType::MText(m)) => assert_eq!(
                m.attachment_point,
                AttachmentPoint::MiddleCenter,
                "MTEXT target must take the source's attachment point"
            ),
            other => panic!("dest MTEXT missing: {other:?}"),
        }
        let text_after = drawn(&mut app, dst_text_h);
        assert!(
            close(text_before, text_after),
            "TEXT must not move: {text_before:?} -> {text_after:?}"
        );
        let mtext_after = drawn(&mut app, dst_mtext_h);
        assert!(
            close(mtext_before, mtext_after),
            "MTEXT must not move: {mtext_before:?} -> {mtext_after:?}"
        );
    }

    #[test]
    fn matchprop_source_glow_survives_preview_refresh_and_destination_apply() {
        use crate::command::StepInput;
        use document::{EntityType, entities::Line, types::Vector3};

        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;

        let mut source = Line::new();
        source.start = Vector3::new(0.0, 0.0, 0.0);
        source.end = Vector3::new(20.0, 10.0, 0.0);
        let source_h = app.tabs[i].scene.add_entity(EntityType::Line(source));

        let mut destination = Line::new();
        destination.start = Vector3::new(30.0, 0.0, 0.0);
        destination.end = Vector3::new(40.0, 10.0, 0.0);
        let destination_h = app.tabs[i].scene.add_entity(EntityType::Line(destination));

        let _ = app.run_command_line("MATCHPROP");
        let _ = app.feed_command(StepInput::EntityPick(source_h, glam::DVec3::ZERO));

        app.refresh_active_cmd_preview(i);
        assert!(
            !app.tabs[i].scene.previews.preview_wires.is_empty(),
            "a generic preview refresh must seed the selected source glow"
        );

        let _ = app.feed_command(StepInput::SelectionComplete(vec![destination_h]));
        assert!(
            app.tabs[i].active_cmd.is_some(),
            "MATCHPROP should remain active for additional destinations"
        );
        assert!(
            !app.tabs[i].scene.previews.preview_wires.is_empty(),
            "applying one destination must immediately restore the source glow"
        );

        app.refresh_active_cmd_preview(i);
        assert!(
            !app.tabs[i].scene.previews.preview_wires.is_empty(),
            "later generic refreshes must not erase the source glow"
        );
    }

    #[test]
    fn handing_over_an_already_open_drawing_switches_to_its_tab() {
        // Double-clicking a drawing that is already open should land on the tab
        // showing it, not load a second copy of the same file.
        use crate::app::Message;
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);

        let path = std::env::temp_dir().join("ocs_already_open.dwg");
        std::fs::write(&path, b"x").unwrap();
        let canon = std::fs::canonicalize(&path).unwrap();

        // Two tabs, the second holding the drawing; leave the first active.
        app.tabs
            .push(crate::app::tab_document::DocumentTab::new_drawing(99));
        let target = app.tabs.len() - 1;
        app.tabs[target].current_path = Some(canon.clone());
        app.active_tab = 0;

        let _ = app.update(Message::FileOpen(FileOpenMsg::OpenExternal(canon.clone())));
        assert_eq!(app.active_tab, target, "should have switched to the tab");
        assert!(
            app.file_jobs.opening.is_none(),
            "an already-open drawing must not start a load"
        );
        assert!(
            app.pending.pending_opens.is_empty(),
            "and must not queue one either"
        );

        // The same file spelled differently (a `..` hop) is still the same file.
        let indirect = canon.parent().unwrap().join("..").join(
            canon
                .strip_prefix(canon.parent().unwrap().parent().unwrap())
                .unwrap(),
        );
        app.active_tab = 0;
        let _ = app.update(Message::FileOpen(FileOpenMsg::OpenExternal(indirect)));
        assert_eq!(
            app.active_tab, target,
            "an unresolved spelling of the same path must still match the tab"
        );
        assert!(app.file_jobs.opening.is_none(), "still no second load");

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn the_missing_fonts_prompt_survives_a_second_drawing_opened_after_it() {
        // Several drawings dropped at once open one after another. Each one
        // that lacks fonts asks for them, and the second one's prompt used to
        // close the first's and then itself: the prompt is a tool of its
        // drawing, and leaving that drawing closed every open tool of its
        // kind, the fresh one included.
        use crate::app::Message;
        let mut app = OpenCADStudio::new_for_test();
        let dir = std::env::temp_dir();
        let (a, b) = (dir.join("ocs_mf_a.dwg"), dir.join("ocs_mf_b.dwg"));
        std::fs::write(&a, b"x").unwrap();
        std::fs::write(&b, b"x").unwrap();
        let finish = |app: &mut OpenCADStudio, path: &std::path::Path| {
            let id = app
                .file_jobs.opening
                .as_ref()
                .map(|o| o.id)
                .expect("an open in flight");
            let mut doc = document::CadDocument::default();
            let mut style = document::tables::TextStyle::new("GONE");
            style.font_file = "ocs_no_such_font.shx".into();
            doc.text_styles.add(style).unwrap();
            doc.source_path = Some(path.to_string_lossy().into_owned());
            let doc: document::Document = doc.into();
            let caches = crate::scene::build_derived_caches_with_progress(&doc, &|_| {}, None);
            app.update_root(Message::DocumentFile(crate::ui::messages::DocumentFileMsg::FileOpened(
                id,
                Ok(Box::new(("x".into(), path.to_path_buf(), doc, caches, None))),
            )))
        };
        let prompt_open = |app: &OpenCADStudio| {
            app.active_modal == Some(crate::app::ModalKind::MissingFonts)
                || app.tool_open(crate::app::ModalKind::MissingFonts)
        };

        let _ = app.update_root(Message::DocumentFile(crate::ui::messages::DocumentFileMsg::FileDropped(a.clone())));
        let _ = app.update_root(Message::DocumentFile(crate::ui::messages::DocumentFileMsg::FileDropped(b.clone())));
        assert_eq!(app.pending.pending_opens.front(), Some(&b), "the second drop waits");

        let _ = finish(&mut app, &a);
        assert!(prompt_open(&app), "the first drawing asks for its fonts");

        // The queue hands the second drawing over once the first is in.
        let _ = app.update_root(Message::FileOpen(FileOpenMsg::OpenExternal(b.clone())));
        let _ = finish(&mut app, &b);
        assert!(
            prompt_open(&app),
            "the second drawing's prompt must still be up"
        );
        assert!(app.missing_fonts_ui.missing_fonts.is_some());

        let _ = std::fs::remove_file(&a);
        let _ = std::fs::remove_file(&b);
    }

    #[test]
    fn a_second_handoff_queues_instead_of_displacing_the_first() {
        // `opening` is one slot, and `on_file_opened` drops any result that
        // arrives once it is clear — so without the queue, two drawings handed
        // over at the same moment (select several files in a file manager: one
        // process each, all arriving together) would leave one tab and silently
        // lose the rest.
        use crate::app::Message;
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);

        // Any existing file will do: OpenRecent only stats it, and the actual
        // load is an async Task this test drops.
        let dir = std::env::temp_dir();
        let (a, b) = (dir.join("ocs_si_a.dwg"), dir.join("ocs_si_b.dwg"));
        std::fs::write(&a, b"x").unwrap();
        std::fs::write(&b, b"x").unwrap();

        let _ = app.update(Message::FileOpen(FileOpenMsg::OpenExternal(a.clone())));
        assert!(
            app.file_jobs.opening.is_some(),
            "first handoff should start an open, not queue"
        );
        assert!(app.pending.pending_opens.is_empty(), "nothing to queue yet");

        let _ = app.update(Message::FileOpen(FileOpenMsg::OpenExternal(b.clone())));
        assert_eq!(
            app.pending.pending_opens.len(),
            1,
            "second handoff arriving mid-open must queue, not be dropped"
        );
        assert_eq!(app.pending.pending_opens.front(), Some(&b));

        // A failed drawing pauses the queue while its recovery report is shown.
        let open_id = app.file_jobs.opening.as_ref().map(|opening| opening.id).unwrap();
        let _ = app.update(Message::DocumentFile(crate::ui::messages::DocumentFileMsg::FileOpened(open_id, Err("boom".into()))));
        assert!(
            app.active_modal == Some(crate::app::ModalKind::Recovery),
            "failed open should show its recovery report"
        );
        assert_eq!(
            app.pending.pending_opens.len(),
            1,
            "queued drawing should wait until the report is acknowledged"
        );
        let _ = app.update(Message::Recovery(RecoveryMsg::Close));
        assert!(
            app.pending.pending_opens.is_empty(),
            "closing the report must release the queued drawing"
        );

        let _ = std::fs::remove_file(&a);
        let _ = std::fs::remove_file(&b);
    }

    #[test]
    fn saving_over_an_existing_drawing_succeeds() {
        for (label, pre_existing) in [("new path", false), ("existing drawing", true)] {
            let path = std::env::temp_dir().join(format!(
                "ocs_save_over_{}_{}.dxf",
                std::process::id(),
                pre_existing,
            ));
            let _ = std::fs::remove_file(&path);
            if pre_existing {
                std::fs::write(&path, b"a previous drawing").unwrap();
            }

            let mut app = OpenCADStudio::new_for_test();
            app.automation_op(r#"{"op":"new"}"#);
            let p = path.to_string_lossy().replace('\\', "\\\\");
            let saved = app.automation_op(&format!(r#"{{"op":"save","path":"{p}"}}"#));
            assert_eq!(saved["ok"], true, "{label}: {}", saved["error"]);
            let saved_again = app.automation_op(r#"{"op":"save"}"#);
            assert_eq!(
                saved_again["ok"], true,
                "normal save: {}",
                saved_again["error"]
            );

            drop(app);
            let sidecar = path.with_file_name(format!(
                ".{}.ocs.lock",
                path.file_name().unwrap().to_string_lossy()
            ));
            let _ = std::fs::remove_file(sidecar);
            let _ = std::fs::remove_file(&path);
        }
    }

    #[test]
    fn save_then_open_round_trips() {
        let mut app = OpenCADStudio::new_for_test();
        let path =
            std::env::temp_dir().join(format!("ocs_automation_test_{}.dxf", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let p = path.to_string_lossy().replace('\\', "\\\\");
        app.automation_op(r#"{"op":"new"}"#);
        assert_eq!(
            app.automation_op(&format!(r#"{{"op":"save","path":"{p}"}}"#))["ok"],
            true
        );
        assert_eq!(
            app.automation_op(&format!(r#"{{"op":"open","path":"{p}"}}"#))["ok"],
            true
        );
        drop(app);
        let sidecar = path.with_file_name(format!(
            ".{}.ocs.lock",
            path.file_name().unwrap().to_string_lossy()
        ));
        let _ = std::fs::remove_file(sidecar);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn open_finalizes_like_the_ui_open_path() {
        let mut app = OpenCADStudio::new_for_test();
        let stale = document::Handle::from(9999);
        app.tabs[app.active_tab].scene.models.solid_models.insert(
            stale,
            ocs_solid::model::make_box([0.0; 3], [1.0; 3]).unwrap(),
        );
        let path = std::env::temp_dir().join(format!(
            "ocs_automation_finalize_test_{}.dxf",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);

        let mut doc = document::Document::new();
        let mut good = document::entities::Circle::new();
        good.center = document::types::Vector3::new(5.0, 5.0, 0.0);
        good.radius = 2.0;
        doc.add_entity(document::EntityType::Circle(good)).unwrap();
        let bytes = crate::io::save_to_bytes(&doc, "dxf", doc.version).expect("save the fixture");
        std::fs::write(&path, bytes).unwrap();

        let p = path.to_string_lossy().replace('\\', "\\\\");
        let result = app.automation_op(&format!(r#"{{"op":"open","path":"{p}"}}"#));
        assert_eq!(result["ok"], true, "{}", result["error"]);
        assert_eq!(result["total"], 1);

        let i = app.active_tab;
        assert!(!app.tabs[i].scene.models.solid_models.contains_key(&stale));
        assert_eq!(
            app.tabs[i].scene.models.material_base_dir.as_deref(),
            path.parent()
        );
        assert!(
            app.tabs[i].scene.session.document.source_path.is_some(),
            "automation open must run the same finalization as a path-based open, which sets source_path (load_bytes alone never does)"
        );

        app.tabs[i].scene.models.solid_models.insert(
            stale,
            ocs_solid::model::make_box([0.0; 3], [1.0; 3]).unwrap(),
        );
        assert_eq!(app.automation_op(r#"{"op":"new"}"#)["ok"], true);
        assert!(app.tabs[i].scene.models.solid_models.is_empty());
        assert!(app.tabs[i].scene.models.material_base_dir.is_none());

        drop(app);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn mtp_in_line_command() {
        use crate::app::Message;
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        {
            app.tabs[0].scene.selection.borrow_mut().view.vp_size = (1920.0, 1080.0);
            app.tabs[0].scene.sync_tiles_from_panes(1920.0, 1080.0);
        }

        // Start LINE
        let _ = app.update(Message::CommandInput("LINE".to_string()));
        let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::Submit));
        assert_eq!(
            app.tabs[0].active_cmd.as_ref().map(|c| c.name()),
            Some("LINE")
        );

        // Type M2P
        let _ = app.update(Message::CommandInput("M2P".to_string()));
        let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::Submit));
        assert_eq!(
            app.tabs[0].active_cmd.as_ref().map(|c| c.name()),
            Some("MTP")
        );
        assert!(app.tabs[0].suspended_cmd.is_some());
        assert_eq!(
            app.tabs[0].suspended_cmd.as_ref().map(|c| c.name()),
            Some("LINE")
        );

        // Point 1: 0,0
        let _ = app.update(Message::CommandInput("0,0".to_string()));
        let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::Submit));
        assert_eq!(
            app.tabs[0].active_cmd.as_ref().map(|c| c.name()),
            Some("MTP")
        );

        // Point 2: 10,20
        let _ = app.update(Message::CommandInput("10,20".to_string()));
        let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::Submit));

        // MTP should have finished and restored LINE, with midpoint (5, 10, 0)
        assert_eq!(
            app.tabs[0].active_cmd.as_ref().map(|c| c.name()),
            Some("LINE")
        );
        assert!(app.tabs[0].suspended_cmd.is_none());
        assert_eq!(app.point_input.last_point, Some(glam::DVec3::new(5.0, 10.0, 0.0)));

        // Cancel LINE
        let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::Escape));
        assert!(app.tabs[0].active_cmd.is_none());
    }

    #[test]
    fn mtp_snap_override_starts_the_existing_modifier() {
        use crate::app::Message;
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);

        let _ = app.update(Message::CommandInput("LINE".to_string()));
        let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::Submit));
        let _ = app.update(Message::Snap(SnapMsg::OverrideMtp));

        assert_eq!(
            app.tabs[0].active_cmd.as_ref().map(|c| c.name()),
            Some("MTP")
        );
        assert_eq!(
            app.tabs[0].suspended_cmd.as_ref().map(|c| c.name()),
            Some("LINE")
        );
    }

    #[test]
    fn mtp_escape_restores_parent() {
        use crate::app::Message;
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);

        // Start LINE
        let _ = app.update(Message::CommandInput("LINE".to_string()));
        let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::Submit));
        assert_eq!(
            app.tabs[0].active_cmd.as_ref().map(|c| c.name()),
            Some("LINE")
        );

        // Type MTP
        let _ = app.update(Message::CommandInput("MTP".to_string()));
        let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::Submit));
        assert_eq!(
            app.tabs[0].active_cmd.as_ref().map(|c| c.name()),
            Some("MTP")
        );

        // Escape during MTP
        let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::Escape));
        // Parent LINE must be restored, not cancelled!
        assert_eq!(
            app.tabs[0].active_cmd.as_ref().map(|c| c.name()),
            Some("LINE")
        );
        assert!(app.tabs[0].suspended_cmd.is_none());

        // Escape again cancels LINE
        let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::Escape));
        assert!(app.tabs[0].active_cmd.is_none());
    }

    #[test]
    fn mtp_typing_routing_with_dyn_input() {
        use crate::app::Message;
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        app.prefs.dyn_input = true;

        // Start LINE
        let _ = app.update(Message::CommandInput("LINE".to_string()));
        let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::Submit));
        assert_eq!(
            app.tabs[0].active_cmd.as_ref().map(|c| c.name()),
            Some("LINE")
        );

        // Simulate typing 'm', '2', 'p' character by character
        let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::AppendChar("m".to_string())));
        assert_eq!(app.command_line.input, "M");

        // The digit '2' must stay in command_line.input instead of routing to dyn fields!
        let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::AppendChar("2".to_string())));
        assert_eq!(app.command_line.input, "M2");

        let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::AppendChar("p".to_string())));
        assert_eq!(app.command_line.input, "M2P");

        // Submit triggers MTP
        let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::Submit));
        assert_eq!(
            app.tabs[0].active_cmd.as_ref().map(|c| c.name()),
            Some("MTP")
        );
    }

    #[test]
    fn from_relative_offset_starts_line() {
        let mut app = from_line_test_app();
        for token in ["FROM", "10,10", "@5,0"] {
            from_submit(&mut app, token);
        }
        assert!(app.tabs[0].scene.session.document.entities().next().is_none());
        assert_eq!(
            app.tabs[0].active_cmd.as_ref().unwrap().point_step_details().map_or(None, |cap| cap.resolved_anchor()),
            Some(glam::DVec3::new(15.0, 10.0, 0.0))
        );
        assert_eq!(app.point_input.last_point, Some(glam::DVec3::new(15.0, 10.0, 0.0)));
        assert!(app.tabs[0].suspended_cmd.is_none());
    }

    #[test]
    fn from_polar_offset_starts_line() {
        let mut app = from_line_test_app();
        for token in ["_FROM", "0,0", "@10<90"] {
            from_submit(&mut app, token);
        }
        assert!(app.tabs[0].scene.session.document.entities().next().is_none());
        let anchor = app.tabs[0]
            .active_cmd
            .as_ref()
            .unwrap()
            .point_step_details().map_or(None, |cap| cap.resolved_anchor())
            .unwrap();
        assert!((anchor - glam::DVec3::new(0.0, 10.0, 0.0)).length() < 1e-9);
    }

    /// A command that ends without dropping its preview leaves no tracking
    /// line in the drawing (#6374).
    #[test]
    fn a_tracking_guide_goes_with_the_command_that_showed_it() {
        let mut app = from_line_test_app();
        let wire = |name: &str| {
            crate::scene::WireModel::solid_f64(name.into(), vec![[0.0; 3], [1.0, 0.0, 0.0]], [1.0; 4], false)
        };
        let i = app.active_tab;
        app.tabs[i].scene.set_preview_wires(vec![wire("kept"), wire("__otrack_guide__")]);
        let left = |app: &OpenCADStudio| app.tabs[i].scene.previews.preview_wires.len();
        let _ = app.update(Message::Noop);
        assert_eq!(left(&app), 2, "the running command keeps it");
        app.tabs[i].active_cmd = None;
        let _ = app.update(Message::Noop);
        assert_eq!(left(&app), 1);
    }

    #[test]
    fn from_direct_distance_starts_line() {
        for tracked in [false, true] {
            let mut app = from_line_test_app();
            for token in ["FROM", "0,0"] {
                from_submit(&mut app, token);
            }
            app.tabs[0].last_cursor_world = glam::DVec3::new(20.0, 0.0, 0.0);
            if tracked {
                app.otrack.otrack_active = Some((glam::DVec3::splat(100.0), glam::DVec3::Y));
            }
            from_submit(&mut app, "7");
            assert!(app.tabs[0].scene.session.document.entities().next().is_none());
            assert_eq!(
                app.tabs[0].active_cmd.as_ref().unwrap().point_step_details().map_or(None, |cap| cap.resolved_anchor()),
                Some(glam::DVec3::new(7.0, 0.0, 0.0))
            );
        }
    }

    #[test]
    fn from_escape_offset_restores_parent() {
        let mut app = from_line_test_app();
        for previous in [None, Some(glam::DVec3::new(3.0, 4.0, 0.0))] {
            app.point_input.last_point = previous;
            let prompt = app.tabs[0].active_cmd.as_ref().unwrap().prompt();
            for token in ["FROM", "10,10"] {
                from_submit(&mut app, token);
            }
            let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::Escape));
            assert_eq!(
                app.tabs[0].active_cmd.as_ref().map(|c| c.name()),
                Some("LINE")
            );
            assert_eq!(app.tabs[0].active_cmd.as_ref().unwrap().prompt(), prompt);
            assert!(
                app.tabs[0]
                    .active_cmd
                    .as_ref()
                    .unwrap()
                    .point_step_details().map_or(None, |cap| cap.resolved_anchor())
                    .is_none()
            );
            assert_eq!(app.point_input.last_point, previous);
            assert!(app.tabs[0].suspended_cmd.is_none());
            assert!(app.tabs[0].scene.session.document.entities().next().is_none());
        }
    }

    #[test]
    fn from_script_offset_uses_rotated_ucs() {
        let mut app = from_line_test_app();
        let mut ucs = document::tables::Ucs::new("FROM-test");
        ucs.origin = document::types::Vector3::new(100.0, 200.0, 0.0);
        ucs.x_axis = document::types::Vector3::new(0.0, 1.0, 0.0);
        ucs.y_axis = document::types::Vector3::new(-1.0, 0.0, 0.0);
        app.tabs[0].active_ucs = Some(ucs);
        for token in ["_FROM", "0,0", "@5,0"] {
            let _ = app.feed_active_cmd(token);
        }
        assert!(app.tabs[0].scene.session.document.entities().next().is_none());
        assert_eq!(
            app.tabs[0].active_cmd.as_ref().unwrap().point_step_details().map_or(None, |cap| cap.resolved_anchor()),
            Some(glam::DVec3::new(100.0, 205.0, 0.0))
        );
    }

    #[test]
    fn from_cancel_preserves_existing_line_anchor() {
        for enter in [false, true] {
            for pick_base in [false, true] {
                let mut app = from_line_test_app();
                from_submit(&mut app, "3,4");
                let prompt = app.tabs[0].active_cmd.as_ref().unwrap().prompt();
                from_submit(&mut app, "FROM");
                if pick_base {
                    from_submit(&mut app, "10,10");
                }
                if enter {
                    from_submit(&mut app, "");
                } else {
                    let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::Escape));
                }
                assert_eq!(
                    app.tabs[0].active_cmd.as_ref().map(|c| c.name()),
                    Some("LINE")
                );
                assert_eq!(app.tabs[0].active_cmd.as_ref().unwrap().prompt(), prompt);
                assert_eq!(
                    app.tabs[0].active_cmd.as_ref().unwrap().point_step_details().map_or(None, |cap| cap.resolved_anchor()),
                    Some(glam::DVec3::new(3.0, 4.0, 0.0))
                );
                assert_eq!(app.point_input.last_point, Some(glam::DVec3::new(3.0, 4.0, 0.0)));
                assert!(app.tabs[0].scene.session.document.entities().next().is_none());
            }
        }
    }

    /// A point filter typed at LINE's first point: the filtered axes come
    /// from the first point, the others from the second.
    #[test]
    fn point_filters_combine_two_typed_points() {
        for (filter, expected) in [
            (".X", glam::DVec3::new(10.0, 40.0, 7.0)),
            (".Y", glam::DVec3::new(30.0, 20.0, 7.0)),
            (".Z", glam::DVec3::new(30.0, 40.0, 5.0)),
            (".XY", glam::DVec3::new(10.0, 20.0, 7.0)),
            (".XZ", glam::DVec3::new(10.0, 40.0, 5.0)),
            (".yz", glam::DVec3::new(30.0, 20.0, 5.0)),
        ] {
            let mut app = from_line_test_app();
            for token in [filter, "10,20,5", "30,40,7"] {
                from_submit(&mut app, token);
            }
            let line = app.tabs[0].active_cmd.as_ref().unwrap();
            assert_eq!(line.name(), "LINE", "{filter}");
            assert_eq!(line.point_step_details().map_or(None, |cap| cap.resolved_anchor()), Some(expected), "{filter}");
            assert_eq!(app.point_input.last_point, Some(expected), "{filter}");
            assert!(app.tabs[0].suspended_cmd.is_none(), "{filter}");
        }
    }

    /// A script's point filter takes the axes of the active UCS.
    #[test]
    fn point_filter_script_uses_rotated_ucs() {
        let mut app = from_line_test_app();
        let mut ucs = document::tables::Ucs::new("FILTER-test");
        ucs.origin = document::types::Vector3::new(100.0, 200.0, 0.0);
        ucs.x_axis = document::types::Vector3::new(0.0, 1.0, 0.0);
        ucs.y_axis = document::types::Vector3::new(-1.0, 0.0, 0.0);
        app.tabs[0].active_ucs = Some(ucs);
        for token in [".X", "3,4", "6,8"] {
            let _ = app.feed_active_cmd(token);
        }
        // UCS (3, 8): 3 along the UCS X axis (WCS +Y), 8 along its Y axis
        // (WCS -X).
        assert_eq!(
            app.tabs[0].active_cmd.as_ref().unwrap().point_step_details().map_or(None, |cap| cap.resolved_anchor()),
            Some(glam::DVec3::new(92.0, 203.0, 0.0))
        );
    }

    #[test]
    fn point_filter_cancel_restores_the_line_prompt() {
        for enter in [false, true] {
            let mut app = from_line_test_app();
            from_submit(&mut app, "3,4");
            let prompt = app.tabs[0].active_cmd.as_ref().unwrap().prompt();
            for token in [".X", "10,10"] {
                from_submit(&mut app, token);
            }
            if enter {
                from_submit(&mut app, "");
            } else {
                let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::Escape));
            }
            let line = app.tabs[0].active_cmd.as_ref().unwrap();
            assert_eq!(line.name(), "LINE");
            assert_eq!(line.prompt(), prompt);
            assert_eq!(app.point_input.last_point, Some(glam::DVec3::new(3.0, 4.0, 0.0)));
            assert!(app.tabs[0].suspended_cmd.is_none());
            assert!(app.tabs[0].scene.session.document.entities().next().is_none());
        }
    }

    /// At a prompt that reads a name, `.X` is the name, not a filter.
    #[test]
    fn point_filter_is_text_at_a_name_prompt() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        for token in ["-LAYOUT", "N", ".X"] {
            from_submit(&mut app, token);
        }
        assert!(app.tabs[0].scene.layout_names().contains(&".X".to_string()));
    }

    fn from_submit(app: &mut OpenCADStudio, token: &str) {
        let _ = app.update(Message::CommandInput(token.to_string()));
        let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::Submit));
    }

    fn from_line_test_app() -> OpenCADStudio {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        app.tabs[0].scene.selection.borrow_mut().view.vp_size = (1920.0, 1080.0);
        app.tabs[0].scene.sync_tiles_from_panes(1920.0, 1080.0);
        from_submit(&mut app, "LINE");
        app
    }

    #[test]
    fn snap_override_typed_in_line_command() {
        use crate::app::Message;
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        {
            app.tabs[0].scene.selection.borrow_mut().view.vp_size = (1920.0, 1080.0);
            app.tabs[0].scene.sync_tiles_from_panes(1920.0, 1080.0);
        }

        // Start LINE
        let _ = app.update(Message::CommandInput("LINE".to_string()));
        let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::Submit));
        assert_eq!(
            app.tabs[0].active_cmd.as_ref().map(|c| c.name()),
            Some("LINE")
        );

        // Turn running osnap off to prove override temporarily enables snapping
        app.snapper.snap_enabled = false;
        assert!(!app.snapper.snap_enabled);

        // Type MID at first point prompt
        let _ = app.update(Message::CommandInput("MID".to_string()));
        let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::Submit));

        // LINE remains the active command
        assert_eq!(
            app.tabs[0].active_cmd.as_ref().map(|c| c.name()),
            Some("LINE")
        );
        // Snapper is now forced on with only Midpoint enabled
        assert!(app.snapper.snap_enabled);
        assert_eq!(app.snapper.enabled.len(), 1);
        assert!(
            app.snapper
                .enabled
                .contains(&crate::snap::SnapType::Midpoint)
        );

        // Submit first point (0,0)
        let _ = app.update(Message::CommandInput("0,0".to_string()));
        let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::Submit));

        // Override is consumed by the point commit, restoring snap_enabled == false
        assert!(!app.snapper.snap_enabled);

        // At next point prompt, type END
        let _ = app.update(Message::CommandInput("END".to_string()));
        let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::Submit));
        assert!(app.snapper.snap_enabled);
        assert!(
            app.snapper
                .enabled
                .contains(&crate::snap::SnapType::Endpoint)
        );

        // Escape cancels LINE and clears unconsumed snap override
        let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::Escape));
        assert!(app.tabs[0].active_cmd.is_none());
        assert!(!app.snapper.snap_enabled);
    }

    #[test]
    fn snap_override_feed_token() {
        use crate::app::Message;
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let _ = app.update(Message::CommandInput("LINE".to_string()));
        let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::Submit));

        app.snapper.snap_enabled = false;
        let _ = app.feed_active_cmd("CEN");
        assert!(app.snapper.snap_enabled);
        assert_eq!(app.snapper.enabled.len(), 1);
        assert!(app.snapper.enabled.contains(&crate::snap::SnapType::Center));

        let _ = app.feed_active_cmd("5,5");
        assert!(!app.snapper.snap_enabled);

        let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::Escape));
    }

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
            let mut app = super::OpenCADStudio::new_for_test();
            super::serve_socket(&mut app, 0, &listen_bound);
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
            let mut app = super::OpenCADStudio::new_for_test();
            super::serve_socket_with_idle(&mut app, 0, &listen_bound, Duration::from_millis(300));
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
            let mut app = super::OpenCADStudio::new_for_test();
            super::serve_socket_with_idle(&mut app, 0, &listen_bound, Duration::from_millis(250));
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
        let json = super::entity_json(&document::Document::new(), &entity, "summary", None);
        assert_eq!(json["type"], "Point");
        assert_eq!(json["display_type"], "Point");
    }

    #[test]
    fn entity_json_display_type_qualifies_the_label() {
        let entity = document::EntityType::Point(document::entities::Point::new());
        let json = super::entity_json(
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
        let mut app = super::OpenCADStudio::new_for_test();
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
}

/// A file's format: "dxf", "dwg", or a converter's lowercase name.
pub(super) fn source_format(path: Option<&std::path::Path>, source_is_dxf: bool) -> String {
    let converter = path
        .and_then(std::path::Path::extension)
        .and_then(|ext| ocs_save::external_format(&ext.to_string_lossy()));
    match converter {
        Some(format) => format.name().to_ascii_lowercase(),
        None if source_is_dxf => "dxf".to_string(),
        None => "dwg".to_string(),
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod mtext_loss_tests {
    use crate::app::OpenCADStudio;
    use document::{DxfVersion, EntityType};
    use serde_json::json;

    const OLD_DWG_LOSSES: &str =
        "MTEXT data (columns on 1 MTEXT object(s), box_height on 1 MTEXT object(s))";

    /// A tab holding one MTEXT with columns and a defined box height.
    fn app() -> OpenCADStudio {
        let mut app = OpenCADStudio::new_for_test();
        app.tabs
            .push(crate::app::tab_document::DocumentTab::new_drawing(1));
        app.active_tab = 1;
        let mut text = document::entities::MText::with_value(
            "rich",
            document::types::Vector3::new(0., 0., 0.),
        );
        text.column_data.column_type = 1;
        text.column_data.column_count = 2;
        text.rectangle_height = Some(30.);
        app.tabs[1]
            .scene
            .session.document
            .add_entity(EntityType::MText(Box::new(text)))
            .unwrap();
        app
    }

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "ocs_mtext_loss_{name}_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_headless_save_needs_allow_lossy_for_mtext_losses() {
        let mut app = app();
        let dir = scratch("save");
        let old = dir.join("old.dwg");
        let req = |allow: bool| {
            json!({"op": "save", "path": old, "target_version": "2004", "allow_lossy": allow})
                .to_string()
        };
        let refused = app.automation_op(&req(false));
        assert_eq!(refused["ok"], false, "{refused}");
        let error = refused["error"].as_str().unwrap();
        assert!(error.starts_with("save: conversion would drop "), "{error}");
        assert!(error.contains(OLD_DWG_LOSSES), "{error}");
        assert!(!old.exists());
        let saved = app.automation_op(&req(true));
        assert_eq!(saved["ok"], true, "{saved}");
        assert_eq!(
            saved["mtext_losses"],
            json!([
                {"feature": "columns", "objects": 1},
                {"feature": "box_height", "objects": 1},
            ])
        );
        assert!(old.is_file());
        // DXF 2018 keeps everything: no acknowledgement needed.
        let dxf = app.automation_op(
            &json!({"op": "save", "path": dir.join("new.dxf"), "target_version": "2018"})
                .to_string(),
        );
        assert_eq!(dxf["ok"], true, "{dxf}");
        assert_eq!(dxf["mtext_losses"], json!([]));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_verified_save_and_the_audit_report_mtext_losses() {
        let mut app = app();
        let dir = scratch("verified");
        let path = dir.join("old.dwg");
        let req = |allow: bool| {
            json!({
                "path": path,
                "target_format": "dwg",
                "target_version": "2004",
                "allow_lossy": allow,
            })
        };
        let refused = app.save_verified_request(&req(false)).unwrap_err();
        assert_eq!(refused["code"], "lossy_conversion_not_acknowledged");
        assert!(refused["error"].as_str().unwrap().contains(OLD_DWG_LOSSES));
        assert_eq!(refused["mtext_losses"].as_array().map(Vec::len), Some(2));
        assert!(!path.exists());
        let mut audit_req = req(false);
        audit_req["op"] = "audit".into();
        let audit = app.automation_op(&audit_req.to_string());
        assert_eq!(audit["target"]["lossless"], false, "{audit}");
        assert_eq!(audit["target"]["dropped_on_save"], 0);
        assert_eq!(
            audit["target"]["mtext_losses"].as_array().map(Vec::len),
            Some(2)
        );
        let saved = app.save_verified_request(&req(true)).unwrap();
        assert_eq!(saved["verified"], true, "{saved}");
        assert_eq!(saved["mtext_losses"].as_array().map(Vec::len), Some(2));
        let modern = app
            .automation_op(r#"{"op": "audit", "target_format": "dwg", "target_version": "2018"}"#);
        assert_eq!(modern["target"]["lossless"], true, "{modern}");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_control_save_refuses_without_allow_lossy() {
        let mut app = app();
        let dir = scratch("control");
        let path = dir.join("old.dwg");
        let mut call = |allow: bool| {
            let state = app.control_state();
            let req = json!({
                "op": "save",
                "path": path,
                "target_version": "2004",
                "allow_lossy": allow,
                "protocol": 1,
                "document_id": state["document_id"],
                "revision": state["revision"],
                "client_id": "test",
                "request_id": format!("mtext-loss-{allow}"),
            });
            let (reply, task) = app.control_request(req);
            app.drive_headless_task(task).unwrap();
            reply
        };
        let refused = call(false);
        assert_eq!(
            refused["code"], "lossy_conversion_not_acknowledged",
            "{refused}"
        );
        let error = refused["error"].as_str().unwrap();
        assert!(error.starts_with("Conversion would drop "), "{error}");
        assert!(error.contains(OLD_DWG_LOSSES), "{error}");
        assert_eq!(refused["mtext_losses"].as_array().map(Vec::len), Some(2));
        assert!(!path.exists());
        let saved = call(true);
        assert_ne!(
            saved["code"], "lossy_conversion_not_acknowledged",
            "{saved}"
        );
        assert!(path.is_file(), "{saved}");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_cli_export_to_an_older_target_needs_allow_lossy() {
        let app = app();
        let dir = scratch("cli");
        let input = dir.join("source.dwg");
        crate::io::save_as_version(&app.tabs[1].scene.session.document, &input, DxfVersion::AC1032)
            .unwrap();
        for name in ["old.dwg", "old.dxf"] {
            let old = dir.join(name);
            assert_eq!(
                super::export_headless(&input, &old, Some("2004"), false),
                3,
                "{name}"
            );
            assert!(!old.exists(), "{name}");
            assert_eq!(
                super::export_headless(&input, &old, Some("2004"), true),
                0,
                "{name}"
            );
            assert!(old.is_file(), "{name}");
        }
        let new = dir.join("new.dwg");
        assert_eq!(super::export_headless(&input, &new, Some("2018"), false), 0);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_cli_export_leaves_out_what_a_converter_cannot_hold_with_allow_lossy() {
        let dir = scratch("cli-converter");
        let input = dir.join("source.dwg");
        let mut doc = document::Document::new();
        let line = document::entities::Line::from_points(
            document::types::Vector3::ZERO,
            document::types::Vector3::new(4.0, 3.0, 0.0),
        );
        doc.add_entity(document::EntityType::Line(line)).unwrap();
        let picture = document::entities::RasterImage::new(
            "photo.png",
            document::types::Vector3::ZERO,
            4.0,
            4.0,
        );
        doc.add_entity(document::EntityType::RasterImage(Box::new(picture))).unwrap();
        crate::io::save_as_version(&doc, &input, DxfVersion::AC1032).unwrap();

        let output = dir.join("drawing.ifcx");
        assert_eq!(super::export_headless(&input, &output, None, false), 3);
        assert!(!output.exists());
        assert_eq!(super::export_headless(&input, &output, None, true), 0);
        let written = crate::io::load_file(&output).unwrap();
        let kinds = |wanted: fn(&document::EntityType) -> bool| {
            written.entities().filter(|entity| wanted(entity)).count()
        };
        assert_eq!(kinds(|entity| matches!(entity, document::EntityType::Line(_))), 1);
        assert_eq!(kinds(|entity| matches!(entity, document::EntityType::RasterImage(_))), 0);
        std::fs::remove_dir_all(&dir).ok();
    }
}

#[cfg(test)]
mod type_name_tests {
    /// #2592: Objects By Type takes the names the node library shows.
    #[test]
    fn the_node_library_names_find_their_objects() {
        let xline = document::EntityType::XLine(Default::default());
        assert!(super::entity_type_matches(&xline, "Construction Line"));
        assert!(super::entity_type_matches(&xline, "XLine"));
        assert!(!super::entity_type_matches(&xline, "Line"));
        assert!(!super::entity_type_matches(&xline, "Object"));
    }

    fn civil_entity(dxf_name: &str) -> document::EntityType {
        document::EntityType::Extended(Box::new(document::entities::ExtendedEntity {
            common: document::entities::EntityCommon::new(),
            data: document::entities::ExtendedEntityData::Civil(
                document::classes::ToolsetEntity::from_parts(dxf_name, "", None),
            ),
        }))
    }

    /// R3.2: a civil entity is findable by its class name, not only as
    /// "Extended Entity" or through `where /data/Civil/dxf_name`.
    #[test]
    fn civil_class_names_find_extended_entities() {
        let alignment = civil_entity("AECC_ALIGNMENT");
        assert!(super::entity_type_matches(&alignment, "AECC_ALIGNMENT"));
        // Case-insensitive, like every other name comparison here.
        assert!(super::entity_type_matches(&alignment, "aecc_alignment"));
        // The registered-class arm reports its dxf_name through `class_name`
        // too; a class the query did not ask for still does not match.
        let point = civil_entity("AECC_COGO_POINT");
        assert!(super::entity_type_matches(&point, "AECC_COGO_POINT"));
        assert!(!super::entity_type_matches(&point, "AECC_ALIGNMENT"));
        assert!(!super::entity_type_matches(&alignment, "AECC_COGO_POINT"));
    }

    /// Existing behavior is untouched: the UI name still matches, and the
    /// "ENTITY" placeholder stays blacklisted.
    #[test]
    fn extended_entities_keep_their_ui_name_and_entity_blacklist() {
        let point = civil_entity("AECC_COGO_POINT");
        assert!(super::entity_type_matches(&point, "Extended Entity"));
        assert_eq!(crate::entities::names::ui_name(&point), "COGO Point");
        assert!(super::entity_type_matches(&point, "COGO Point"));
        assert!(!super::entity_type_matches(&point, "ENTITY"));
        // A native entity does not start matching civil class names.
        let line = document::EntityType::Line(Default::default());
        assert!(super::entity_type_matches(&line, "Line"));
        assert!(!super::entity_type_matches(&line, "AECC_ALIGNMENT"));
    }
}
