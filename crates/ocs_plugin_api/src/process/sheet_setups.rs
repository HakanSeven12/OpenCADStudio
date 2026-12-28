//! The title blocks a plugin offers for plan sheets (API v108): what it has
//! for a paper, asked without waiting, and the word that the sheets are made.

use super::*;

/// The first API version with sheet setups.
const SINCE: u32 = 108;

/// The most characters of a label that a list shows.
const LABEL_LENGTH: usize = 200;

/// The longest id in bytes. The host keeps it in the drawing, in a string
/// that holds no more.
const ID_LENGTH: usize = 255;

/// The least room for a view on the sheet, in millimetres.
const LEAST_ROOM: f64 = 1.0;

/// A title block that a plugin offers for a paper.
#[derive(Clone, Debug, PartialEq)]
pub struct SheetSetup {
    /// Tells it from the others of the same plugin.
    pub id: String,
    pub label: String,
    /// Left, right, top and bottom, in millimetres.
    pub margins: [f64; 4],
}

/// The setups in the answer of a plugin for a `paper` of this width and height
/// in millimetres. One that cannot be used is left out: without an id and a
/// label, with the id of one before it, or with margins that are negative or
/// leave no room for a view.
pub fn read_setups(answer: &serde_json::Value, paper: [f64; 2]) -> Vec<SheetSetup> {
    let mut found: Vec<SheetSetup> = Vec::new();
    for entry in answer.as_array().into_iter().flatten() {
        if let Some(setup) = read_setup(entry, paper) {
            if found.iter().all(|other| other.id != setup.id) {
                found.push(setup);
            }
        }
    }
    found
}

fn read_setup(entry: &serde_json::Value, paper: [f64; 2]) -> Option<SheetSetup> {
    let id = entry.get("id")?.as_str()?;
    if id.is_empty() || id.len() > ID_LENGTH || id.chars().any(char::is_control) {
        return None;
    }
    let label: String = entry
        .get("label")?
        .as_str()?
        .split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(LABEL_LENGTH)
        .collect();
    if label.is_empty() {
        return None;
    }
    let sides = entry.get("margins")?;
    let mut margins = [0.0; 4];
    for (margin, side) in margins.iter_mut().zip(["left", "right", "top", "bottom"]) {
        *margin = sides.get(side)?.as_f64().filter(|mm| *mm >= 0.0)?;
    }
    let [left, right, top, bottom] = margins;
    let room = (paper[0] - left - right).min(paper[1] - top - bottom);
    (room >= LEAST_ROOM).then(|| SheetSetup {
        id: id.to_owned(),
        label,
        margins,
    })
}

impl PluginProcess {
    /// Whether the plugin offers title blocks for new sheets: the
    /// `sheet_setup` key of its declarations (API v108).
    pub fn offers_sheet_setups(&self) -> bool {
        self.v4.is_some() && offers(self.manifest.api_version, self.declarations_json.as_ref())
    }

    /// Ask what the plugin has for the paper of `request` without waiting:
    /// `waker` is called whenever the plugin sends something, and
    /// [`Self::poll_sheet_setups`] then serves it. The plugin only reads the
    /// drawing meanwhile. Until its answer the plugin takes no other call.
    #[allow(clippy::result_large_err)]
    pub fn begin_sheet_setups(
        &self,
        tab_index: usize,
        request: &serde_json::Value,
        waker: DispatchWaker,
    ) -> Result<(), PluginError> {
        let v4 = self.sheet_setup_connection()?;
        let request = HostRequest::SheetSetups {
            tab_index,
            request: request.to_string(),
        };
        v4.begin_question(request, waker).map(|_| ())
    }

    /// Serve the question of [`Self::begin_sheet_setups`]: the plugin's reads
    /// are answered with `host`, and with an empty drawing when there is none:
    /// the user closed the drawing meanwhile. The answer of the plugin, or its
    /// error, once it is there; `Ok(None)` while the plugin still works.
    #[allow(clippy::result_large_err)]
    pub fn poll_sheet_setups(
        &self,
        host: Option<&mut dyn HostApi>,
    ) -> Result<Option<Result<serde_json::Value, String>>, PluginError> {
        let v4 = self.sheet_setup_connection()?;
        let mut none = NullHost::default();
        let host = host.unwrap_or(&mut none);
        match v4.poll_dispatch(host, &mut |_| {})? {
            None => Ok(None),
            Some(HostResponse::ToolResult(answer)) => {
                Ok(Some(answer.and_then(|text| {
                    serde_json::from_str(&text).map_err(|error| error.to_string())
                })))
            }
            Some(other) => Err(PluginError::UnexpectedResponse(Box::new(other))),
        }
    }

    /// Tell the plugin of the sheets of `request` and wait until it has drawn
    /// on them. The inner error is the plugin's own.
    #[allow(clippy::result_large_err)]
    pub fn sheets_made(
        &self,
        host: &mut dyn HostApi,
        request: &serde_json::Value,
    ) -> Result<Result<(), String>, PluginError> {
        let v4 = self.sheet_setup_connection()?;
        let request = HostRequest::SheetsMade {
            tab_index: host.tab_index(),
            request: request.to_string(),
        };
        match v4.call(host, request, &mut |_| {})? {
            HostResponse::ToolResult(answer) => Ok(answer.map(|_| ())),
            other => Err(PluginError::UnexpectedResponse(Box::new(other))),
        }
    }

    #[allow(clippy::result_large_err)]
    fn sheet_setup_connection(&self) -> Result<&V4Connection, PluginError> {
        self.v4
            .as_ref()
            .filter(|_| self.manifest.api_version >= SINCE)
            .ok_or_else(|| {
                PluginError::Runner("the plugin predates sheet setups (API v108)".into())
            })
    }
}

fn offers(api_version: u32, declarations: Option<&serde_json::Value>) -> bool {
    api_version >= SINCE
        && declarations.and_then(|json| json.get("sheet_setup")) == Some(&serde_json::json!(true))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn entry(id: &str, label: &str, margins: [f64; 4]) -> serde_json::Value {
        let [left, right, top, bottom] = margins;
        json!({
            "id": id,
            "label": label,
            "margins": { "left": left, "right": right, "top": top, "bottom": bottom },
        })
    }

    #[test]
    fn choices_that_cannot_be_used_are_left_out() {
        const A3: [f64; 2] = [420.0, 297.0];
        const FINE: [f64; 4] = [10.0, 11.0, 12.0, 60.0];
        let one = |entry: serde_json::Value| read_setups(&json!([entry]), A3);
        assert_eq!(
            one(entry("drawing:A3 \"x\"", "Office A3", FINE)),
            [SheetSetup {
                id: "drawing:A3 \"x\"".into(),
                label: "Office A3".into(),
                margins: FINE,
            }]
        );
        for margins in [
            [-1.0, 10.0, 10.0, 10.0],
            [10.0, 10.0, 10.0, -0.1],
            [210.0, 210.0, 10.0, 10.0],
            [10.0, 10.0, 150.0, 146.5],
        ] {
            assert_eq!(one(entry("a", "A", margins)), [], "{margins:?}");
        }
        // Room for a view of one millimetre is the least.
        assert_eq!(one(entry("a", "A", [10.0, 10.0, 150.0, 146.0])).len(), 1);
        assert_eq!(one(entry("a", "A", [0.0; 4])).len(), 1);
        for broken in [
            json!({ "id": "a", "label": "A" }),
            json!({ "id": "a", "label": "A", "margins": { "left": 1, "right": 1, "top": 1 } }),
            json!({ "id": "a", "label": "A", "margins":
                { "left": "1", "right": 1, "top": 1, "bottom": 1 } }),
            json!({ "id": "a", "label": "A", "margins":
                { "left": null, "right": 1, "top": 1, "bottom": 1 } }),
            json!({ "label": "A", "margins": entry("a", "A", FINE)["margins"] }),
            json!({ "id": 7, "label": "A", "margins": entry("a", "A", FINE)["margins"] }),
            entry("", "A", FINE),
            entry("a", " \n ", FINE),
            entry("a\nb", "A", FINE),
            entry(&"x".repeat(256), "A", FINE),
            json!("text"),
        ] {
            assert_eq!(one(broken.clone()), [], "{broken}");
        }
        assert_eq!(one(entry(&"x".repeat(255), "A", FINE)).len(), 1);

        let twice = json!([
            entry("a", "First", FINE),
            entry("a", "Second", FINE),
            entry("b", "Third", FINE),
        ]);
        let labels: Vec<_> = read_setups(&twice, A3)
            .into_iter()
            .map(|own| own.label)
            .collect();
        assert_eq!(labels, ["First", "Third"]);
        assert_eq!(one(entry("a", "Two\r\n lines", FINE))[0].label, "Two lines");
        let long = one(entry("a", &"\u{e9}".repeat(10_000), FINE));
        assert_eq!(long[0].label.chars().count(), 200);
        assert_eq!(read_setups(&json!({ "id": "a" }), A3), []);
    }

    #[test]
    fn only_a_plugin_that_declares_it_is_asked() {
        let yes = json!({ "sheet_setup": true });
        assert!(offers(108, Some(&yes)));
        assert!(!offers(107, Some(&yes)));
        assert!(!offers(108, Some(&json!({ "sheet_setup": false }))));
        assert!(!offers(108, Some(&json!({ "sheet_setup": "true" }))));
        assert!(!offers(108, Some(&json!({ "commands": [] }))));
        assert!(!offers(108, None));
    }
}
