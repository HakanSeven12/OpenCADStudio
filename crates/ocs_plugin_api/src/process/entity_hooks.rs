//! The calls that hand an entity a plugin owns to that plugin (API v53): a
//! double-click on it and a pick of one of the plugin's right-click menu
//! entries.

use super::*;

impl PluginProcess {
    /// Offer a double-click on `handle` at world `point` to the plugin (API
    /// v53) and wait for its answer, serving its HostApi requests meanwhile.
    /// `Ok(false)` for a plugin that predates the call or has no V4
    /// connection: the host then opens its own editor.
    pub fn double_click(
        &self,
        host: &mut dyn HostApi,
        handle: Handle,
        point: [f64; 3],
    ) -> Result<bool, PluginError> {
        let Some(v4) = self.v4.as_ref().filter(|_| self.manifest.api_version >= 53) else {
            return Ok(false);
        };
        let req = HostRequest::DoubleClick {
            tab_index: host.tab_index(),
            handle,
            point,
        };
        match v4.call(host, req, &mut |_| {})? {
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
    /// its HostApi requests meanwhile. `Ok(false)` for a plugin that
    /// predates the call or has no V4 connection.
    pub fn context_menu(
        &self,
        host: &mut dyn HostApi,
        id: &str,
        handles: &[Handle],
    ) -> Result<bool, PluginError> {
        let Some(v4) = self.v4.as_ref().filter(|_| self.manifest.api_version >= 53) else {
            return Ok(false);
        };
        let req = HostRequest::ContextMenu {
            tab_index: host.tab_index(),
            id: id.to_owned(),
            handles: handles.to_vec(),
        };
        match v4.call(host, req, &mut |_| {})? {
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
