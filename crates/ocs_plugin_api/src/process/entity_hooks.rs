//! The calls that hand an entity a plugin owns to that plugin (API v53): a
//! double-click on it and a pick of one of the plugin's right-click menu
//! entries.

use super::*;

impl PluginProcess {
    /// Offer a double-click on `handle` at world `point` to the plugin (API
    /// v53) and wait for its answer, serving its HostApi requests meanwhile.
    /// An interactive command the plugin starts meanwhile is passed to
    /// `on_start_interactive`, as for [`PluginProcess::dispatch`].
    /// `Ok(false)` for a plugin that predates the call or has no V4
    /// connection: the host then opens its own editor.
    pub fn double_click(
        &self,
        host: &mut dyn HostApi,
        handle: Handle,
        point: [f64; 3],
        on_start_interactive: &mut dyn FnMut(u64),
    ) -> Result<bool, PluginError> {
        let Some(v4) = self.v4.as_ref().filter(|_| self.manifest.api_version >= 53) else {
            return Ok(false);
        };
        let req = HostRequest::DoubleClick {
            tab_index: host.tab_index(),
            handle,
            point,
        };
        match v4.call(host, req, on_start_interactive)? {
            HostResponse::Bool(handled) => Ok(handled),
            other => Err(PluginError::UnexpectedResponse(Box::new(other))),
        }
    }

    /// The plugin's right-click menu entries as `(id, label)` pairs, from
    /// the `context_menu` key of its declarations (API v53). Empty for a
    /// plugin that predates them; an entry without a text `id` and `label`
    /// is skipped.
    pub fn context_menu_entries(&self) -> Vec<(String, String)> {
        if self.manifest.api_version < 53 {
            return Vec::new();
        }
        entries(self.declarations_json.as_ref())
    }

    /// The plugin's XDATA property rows, from the `xdata_properties` key of
    /// its declarations (API v69); only entries for an app of its manifest
    /// `xdata_apps` count. Empty for a plugin that predates them.
    pub fn xdata_properties(&self) -> Vec<XdataProperties> {
        if self.manifest.api_version < 69 {
            return Vec::new();
        }
        let apps = &self.manifest.xdata_apps;
        property_entries(self.declarations_json.as_ref())
            .into_iter()
            .filter(|entry| apps.iter().any(|app| app.eq_ignore_ascii_case(&entry.app)))
            .collect()
    }

    /// Hand a pick of the right-click menu entry `id` with the selected
    /// entities the plugin owns, `handles`, to the plugin (API v53) and wait for its answer, serving
    /// its HostApi requests meanwhile. An interactive command the plugin
    /// starts meanwhile is passed to `on_start_interactive`. `Ok(false)` for
    /// a plugin that predates the call or has no V4 connection.
    pub fn context_menu(
        &self,
        host: &mut dyn HostApi,
        id: &str,
        handles: &[Handle],
        on_start_interactive: &mut dyn FnMut(u64),
    ) -> Result<bool, PluginError> {
        let Some(v4) = self.v4.as_ref().filter(|_| self.manifest.api_version >= 53) else {
            return Ok(false);
        };
        let req = HostRequest::ContextMenu {
            tab_index: host.tab_index(),
            id: id.to_owned(),
            handles: handles.to_vec(),
        };
        match v4.call(host, req, on_start_interactive)? {
            HostResponse::Bool(handled) => Ok(handled),
            other => Err(PluginError::UnexpectedResponse(Box::new(other))),
        }
    }
}

/// The `(id, label)` pairs of the `context_menu` key of a plugin's
/// declarations. An entry without a text `id` and `label` is skipped.
fn entries(declarations: Option<&serde_json::Value>) -> Vec<(String, String)> {
    declarations
        .and_then(|json| json.get("context_menu"))
        .and_then(serde_json::Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|entry| {
                    let id = entry.get("id")?.as_str()?;
                    let label = entry.get("label")?.as_str()?;
                    Some((id.to_owned(), label.to_owned()))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// One `xdata_properties` entry of a plugin's declarations (API v69): the
/// `key<separator>value` strings of the plugin's XDATA records under `app`
/// that the Properties window shows as rows of a section titled `title`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XdataProperties {
    pub app: String,
    pub title: String,
    pub separator: String,
    /// Key → row label, in display order.
    pub rows: Vec<(String, String)>,
}

impl XdataProperties {
    /// `(label, value)` for each declared key one of `strings` holds, in
    /// declared order; the first string with the key counts.
    pub fn rows_of(&self, strings: &[&str]) -> Vec<(String, String)> {
        self.rows
            .iter()
            .filter_map(|(key, label)| {
                strings.iter().find_map(|text| {
                    let value = text.strip_prefix(key.as_str())?.strip_prefix(self.separator.as_str())?;
                    Some((label.clone(), value.to_owned()))
                })
            })
            .collect()
    }
}

/// The `xdata_properties` entries of a plugin's declarations: `{ "app",
/// "title", "separator", "rows": [{ "key", "label" }] }`. `separator`
/// defaults to `=`, `title` to the app and a row's `label` to its key; an
/// entry without an `app` or rows, or a row without a `key`, is skipped.
fn property_entries(declarations: Option<&serde_json::Value>) -> Vec<XdataProperties> {
    let text = |value: &serde_json::Value, key: &str| value.get(key).and_then(serde_json::Value::as_str).map(str::to_owned);
    declarations
        .and_then(|json| json.get("xdata_properties"))
        .and_then(serde_json::Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|entry| {
                    let app = text(entry, "app").filter(|app| !app.is_empty())?;
                    let rows: Vec<(String, String)> = entry
                        .get("rows")?
                        .as_array()?
                        .iter()
                        .filter_map(|row| {
                            let key = text(row, "key").filter(|key| !key.is_empty())?;
                            Some((key.clone(), text(row, "label").unwrap_or(key)))
                        })
                        .collect();
                    (!rows.is_empty()).then(|| XdataProperties {
                        title: text(entry, "title").unwrap_or_else(|| app.clone()),
                        separator: text(entry, "separator").filter(|s| !s.is_empty()).unwrap_or_else(|| "=".to_owned()),
                        app,
                        rows,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::{entries, property_entries};
    use crate::host::{Handle, PluginNotification};
    use crate::ipc::protocol::{HostRequest, HostResponse, PluginRequest, PluginResponse};
    use crate::ipc::transport::{recv, send};
    use crate::ipc::v4::protocol::{HostToPluginV4, PluginToHostV4};
    use crate::process::timeout_tests::{
        connected_pair, fake_process, kill_fake_runner, DummyHost,
    };
    use crate::process::v4::V4Connection;
    use crate::process::PluginProcess;
    use crate::test_lock::ENV_LOCK;
    use document::Document;
    use std::sync::Arc;
    use std::thread;

    /// A fake runner that answers one hook call by starting interactive
    /// command `command_id`, then reports the call handled.
    fn runner_starting(
        mut peer: interprocess::local_socket::Stream,
        command_id: u64,
    ) -> thread::JoinHandle<()> {
        thread::spawn(move || {
            let id = match recv::<HostToPluginV4>(&mut peer).expect("read the hook call") {
                HostToPluginV4::Request {
                    id,
                    payload: HostRequest::DoubleClick { .. } | HostRequest::ContextMenu { .. },
                } => id,
                other => panic!("unexpected: {other:?}"),
            };
            let start = PluginToHostV4::Request {
                id: 90,
                tab_id: None,
                payload: PluginRequest::StartInteractive { command_id },
            };
            send(&mut peer, &start).expect("start the command");
            let answer = recv::<HostToPluginV4>(&mut peer).expect("read the start answer");
            assert!(matches!(
                answer,
                HostToPluginV4::Response {
                    payload: PluginResponse::Ok,
                    ..
                }
            ));
            let done = PluginToHostV4::Response {
                id,
                payload: HostResponse::Bool(true),
            };
            send(&mut peer, &done).expect("answer the hook call");
        })
    }

    fn v53_process(host_stream: interprocess::local_socket::Stream) -> PluginProcess {
        let handler: Arc<dyn Fn(Option<u64>, PluginNotification) + Send + Sync> =
            Arc::new(|_, _| {});
        let (mut process, _unused_runner_stream) = fake_process();
        process.v4 = Some(V4Connection::new(host_stream, handler, None).expect("v4 connection"));
        process.manifest.api_version = 53;
        process
    }

    /// A plugin can answer a double-click or a menu pick by starting an
    /// interactive command, say one that opens its edit dialog: the host
    /// learns the command's id, as it does for a dispatched command.
    #[test]
    fn a_command_started_from_a_hook_reaches_the_host() {
        let _env_guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut host = DummyHost::new(Document::default());
        let handle = Handle::new(0x2A);

        let (host_stream, peer) = connected_pair();
        let process = v53_process(host_stream);
        let runner = runner_starting(peer, 9);
        let mut started = None;
        let handled = process
            .double_click(&mut host, handle, [0.0; 3], &mut |id| started = Some(id))
            .expect("double-click answered");
        runner.join().expect("runner thread");
        assert!(handled);
        assert_eq!(started, Some(9), "double-click");
        kill_fake_runner(&process);

        let (host_stream, peer) = connected_pair();
        let process = v53_process(host_stream);
        let runner = runner_starting(peer, 11);
        let mut started = None;
        let handled = process
            .context_menu(&mut host, "edit", &[handle], &mut |id| started = Some(id))
            .expect("menu pick answered");
        runner.join().expect("runner thread");
        assert!(handled);
        assert_eq!(started, Some(11), "menu pick");
        kill_fake_runner(&process);
    }

    /// A plugin can start a command with no host call open, say after its
    /// panel reported a button press: the drain hands over the command's id.
    #[test]
    fn a_command_started_outside_a_call_reaches_the_host() {
        let _env_guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut host = DummyHost::new(Document::default());
        let (host_stream, peer) = connected_pair();
        let process = v53_process(host_stream);
        // Bound after `process`, so dropped before it. On Windows one thread
        // closes the pipes, and an end with unread frames waits there for the
        // other end: dropped after `process`, `peer` would queue behind the
        // end that waits for it, and no later pipe would close.
        let mut peer = peer;
        let start = PluginToHostV4::Request {
            id: 90,
            tab_id: None,
            payload: PluginRequest::StartInteractive { command_id: 13 },
        };
        send(&mut peer, &start).expect("start the command");
        let mut started = None;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while started.is_none() && std::time::Instant::now() < deadline {
            process
                .drain_requests(&mut host, &mut |id| started = Some(id))
                .expect("drain");
        }
        assert_eq!(started, Some(13));
        kill_fake_runner(&process);
    }

    /// The entries come in declared order; a malformed one is skipped and
    /// declarations without the key give none.
    #[test]
    fn context_menu_entries_are_read_from_the_declarations() {
        let json = serde_json::json!({
            "context_menu": [
                { "id": "edit", "label": "Edit pipes" },
                { "id": 7, "label": "Not an id" },
                { "id": "list" },
                { "id": "report", "label": "Report" },
            ]
        });
        assert_eq!(
            entries(Some(&json)),
            [
                ("edit".to_owned(), "Edit pipes".to_owned()),
                ("report".to_owned(), "Report".to_owned()),
            ]
        );
        assert!(entries(Some(&serde_json::json!({ "capabilities": [] }))).is_empty());
        assert!(entries(None).is_empty());
    }

    /// #4962: declared keys become rows in declared order, with their labels;
    /// undeclared keys and keys the record lacks give no row.
    #[test]
    fn xdata_property_rows_follow_the_declaration() {
        let json = serde_json::json!({
            "xdata_properties": [
                {
                    "app": "MYAPP",
                    "title": "Luminaire",
                    "rows": [
                        { "key": "Power_W", "label": "Power [W]" },
                        { "key": "Pos", "label": "Position" },
                        { "key": "Colour" },
                        { "key": "Height_m", "label": "Height [m]" },
                    ]
                },
                { "app": "NOROWS", "rows": [] },
                { "rows": [{ "key": "x" }] },
            ]
        });
        let declared = property_entries(Some(&json));
        assert_eq!(declared.len(), 1);
        assert_eq!((declared[0].title.as_str(), declared[0].separator.as_str()), ("Luminaire", "="));
        let rows = declared[0].rows_of(&["Type=Luminaire", "Power_W=45", "Pos=VL12", "Height_m=8", "Ref=1A2B"]);
        let rows: Vec<(&str, &str)> = rows.iter().map(|(l, v)| (l.as_str(), v.as_str())).collect();
        assert_eq!(rows, [("Power [W]", "45"), ("Position", "VL12"), ("Height [m]", "8")]);
        assert!(property_entries(None).is_empty());
    }
}
