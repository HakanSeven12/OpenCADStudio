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

#[cfg(test)]
mod tests {
    use super::entries;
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
}
