//! Provisional preview overlays (API v52, stage S09 part 3): the ops
//! `entity.stage@1` and `entity.stage_discard@1`.
//!
//! A plugin asks the host to stage a provisional entity while its command
//! runs: a bounded preview-wire display — the existing preview-wire shapes
//! the grip drags already cross — shown beside the tool temporary graphics
//! and owned by the overlay store. Staging is the Stage effect: nothing is
//! persisted, no undo step is opened, and the overlay never enters the
//! record layer, so any sequence of stage and discard leaves the persisted
//! bytes unchanged (the plan's P5). The overlay is removed by the plugin's
//! discard, by the host's teardown — the staging plugin's death or
//! disablement, the tab's close, the settle deadline — and its commit is
//! the gesture's own write (`entity.update@1`), which lands one undo step.
//!
//! Caps (the boundary's overlay caps; the per-item and per-request frame
//! caps are checked before any work): at most
//! [`ocs_plugin_api::ops::MAX_STAGE_OVERLAYS`] overlays per plugin and tab,
//! each at most [`ocs_plugin_api::ops::MAX_STAGE_OVERLAY_BYTES`] and at
//! most [`ocs_plugin_api::ops::MAX_STAGE_WIRES`] wires, with keys of at
//! most [`ocs_plugin_api::ops::MAX_STAGE_KEY_CHARS`] characters. A stage
//! that would cross the overlay cap is refused with a reason, never
//! truncated. The plan names no settle deadline, so the host applies
//! [`ocs_plugin_api::ops::STAGE_MAX_AGE_MS`]: an overlay not re-staged
//! under the same key within it is torn down.

use document::Handle;

use ocs_plugin_api::host::PreviewWire;
use ocs_plugin_api::ops::{self, OpItemOutcome, OpItemResult, OpRequest, OpResponse};

use crate::app::plugin::ops::OpContext;

/// One staged overlay as the host keeps it (display-session state only,
/// never persisted).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct StagedOverlay {
    /// The plugin's key for this overlay: re-staging the same key replaces
    /// the overlay and refreshes its age.
    pub key: String,
    /// The registry kind the preview is staged against, when the item
    /// names one.
    pub kind: Option<String>,
    /// The object the preview is staged against, when the item names one.
    pub handle: Option<Handle>,
    /// The revision the preview was computed from, when the item names one.
    pub expected_rev: Option<u64>,
    /// The provisional display: the existing preview wires.
    pub wires: Vec<PreviewWire>,
    /// The wire list's JSON length, kept for the per-overlay byte cap.
    pub bytes: usize,
    /// When the overlay was last staged (the settle deadline's clock).
    pub staged_at: std::time::Instant,
}

/// The tab's staged overlays, keyed by the staging plugin's authenticated
/// id. Never persisted; a set dies with its plugin.
#[derive(Default)]
pub(crate) struct PluginOverlayStore {
    sets: rustc_hash::FxHashMap<String, Vec<StagedOverlay>>,
}

impl PluginOverlayStore {
    /// Whether any overlay is staged at all.
    #[cfg(test)]
    pub(crate) fn is_empty(&self) -> bool {
        self.sets.values().all(Vec::is_empty)
    }

    /// How many overlays `plugin` holds.
    pub(crate) fn count(&self, plugin: &str) -> usize {
        self.sets.get(plugin).map_or(0, Vec::len)
    }

    /// Whether `plugin` holds an overlay under `key`.
    pub(crate) fn holds_key(&self, plugin: &str, key: &str) -> bool {
        self.sets
            .get(plugin)
            .is_some_and(|set| set.iter().any(|staged| staged.key == key))
    }

    /// Stage one overlay for `plugin`: an existing overlay under the same
    /// key is replaced (the re-stage refreshes the settle deadline's
    /// clock). Refuses with a reason; the caller has checked the request's
    /// whole projected count (the handler), so this is the defensive
    /// boundary check.
    pub(crate) fn stage(&mut self, plugin: &str, overlay: StagedOverlay) -> Result<usize, String> {
        if overlay.bytes > ops::MAX_STAGE_OVERLAY_BYTES {
            return Err(format!(
                "overlay {:?} carries {} bytes of wires; the per-overlay cap is {}",
                overlay.key,
                overlay.bytes,
                ops::MAX_STAGE_OVERLAY_BYTES
            ));
        }
        let set = self.sets.entry(plugin.to_owned()).or_default();
        let count = set.len();
        match set.iter_mut().find(|staged| staged.key == overlay.key) {
            Some(staged) => {
                *staged = overlay;
                Ok(count)
            }
            None => {
                if count >= ops::MAX_STAGE_OVERLAYS {
                    return Err(format!(
                        "plugin {plugin} would hold {} staged overlays; the per-plugin cap is {}",
                        count + 1,
                        ops::MAX_STAGE_OVERLAYS
                    ));
                }
                set.push(overlay);
                Ok(count + 1)
            }
        }
    }

    /// Discard one overlay by key, or the plugin's whole set with `None`.
    /// Returns how many overlays went, or a reason for an unknown key.
    pub(crate) fn discard(&mut self, plugin: &str, key: Option<&str>) -> Result<usize, String> {
        let Some(set) = self.sets.get_mut(plugin) else {
            return match key {
                None => Ok(0),
                Some(key) => Err(format!("plugin {plugin} holds no overlay under {key:?}")),
            };
        };
        match key {
            None => {
                let removed = set.len();
                set.clear();
                Ok(removed)
            }
            Some(key) => {
                let Some(position) = set.iter().position(|staged| staged.key == key) else {
                    return Err(format!("plugin {plugin} holds no overlay under {key:?}"));
                };
                set.remove(position);
                Ok(1)
            }
        }
    }

    /// The wires of every overlay, staging plugins in name order (the
    /// render projection).
    pub(crate) fn wires(&self) -> Vec<ocs_render::scene::WireModel> {
        let mut plugins: Vec<&String> = self.sets.keys().collect();
        plugins.sort();
        let mut out = Vec::new();
        for plugin in plugins {
            for staged in &self.sets[plugin] {
                out.extend(crate::app::plugin_host::convert_preview_wires(
                    staged.wires.clone(),
                ));
            }
        }
        out
    }

    /// Remove the sets of plugins the predicate reports as gone
    /// (`retain_alive` parity with grips and classes). Returns whether
    /// anything changed.
    pub(crate) fn retain_alive(&mut self, alive: impl Fn(&str) -> bool) -> bool {
        let dead: Vec<String> = self
            .sets
            .keys()
            .filter(|plugin| !alive(plugin))
            .cloned()
            .collect();
        let mut changed = false;
        for plugin in dead {
            changed |= self.sets.remove(&plugin).is_some_and(|set| !set.is_empty());
        }
        changed
    }

    /// Tear down overlays older than the settle deadline (an overlay
    /// re-staged under the same key ages from its re-stage). Returns
    /// whether anything changed.
    pub(crate) fn sweep_deadline(&mut self, now: std::time::Instant) -> bool {
        let mut changed = false;
        for set in self.sets.values_mut() {
            let before = set.len();
            set.retain(|staged| {
                now.duration_since(staged.staged_at).as_millis() as u64 <= ops::STAGE_MAX_AGE_MS
            });
            changed |= set.len() != before;
        }
        changed
    }
}

/// Serves `entity.stage@1`: every item stages one overlay. All-or-nothing —
/// every item is validated and the request's projected overlay count
/// checked before the first item is applied, so a rejected item leaves
/// nothing staged. Reads no document rows; the optional kind and ref are
/// recognized against the registry, which costs no read grant.
pub(crate) fn entity_stage(
    context: &mut OpContext<'_, '_>,
    request: &OpRequest,
) -> Result<OpResponse, String> {
    match ops::check_registry_rules(request) {
        Ok(None) => {}
        Ok(Some(refusal)) => return Ok(refusal),
        Err(message) => return Err(message),
    }
    // Parse and validate every item first: all-or-nothing.
    let parsed: Vec<Result<StagedOverlay, OpItemOutcome>> = request
        .items
        .iter()
        .map(|item| stage_item(context, &item.args_json))
        .collect();
    let any_rejected = parsed.iter().any(Result::is_err);
    // The request's projected overlay count: the plugin's current set plus
    // the new keys this request would add (a re-stage replaces its key).
    if !any_rejected {
        let new_keys = request
            .items
            .iter()
            .filter_map(|item| serde_json::from_str::<serde_json::Value>(&item.args_json).ok())
            .filter_map(|args| {
                args.get("key")
                    .and_then(serde_json::Value::as_str)
                    .map(String::from)
            })
            .collect::<std::collections::BTreeSet<_>>();
        let (store, _) = context.session.staging_parts();
        let existing = store.count(context.plugin_id);
        let replaced = new_keys
            .iter()
            .filter(|key| store.holds_key(context.plugin_id, key))
            .count();
        if existing + new_keys.len() - replaced > ops::MAX_STAGE_OVERLAYS {
            let refusal = request.error_response(
                "TooManyOverlays",
                &format!(
                    "the request would hold {} staged overlays for this plugin; the cap is {}",
                    existing + new_keys.len() - replaced,
                    ops::MAX_STAGE_OVERLAYS
                ),
            );
            return Ok(refusal);
        }
    }
    if any_rejected {
        return Ok(OpResponse {
            request_id: request.request_id,
            results: request
                .items
                .iter()
                .zip(parsed)
                .map(|(item, outcome)| OpItemResult {
                    item_id: item.item_id,
                    outcome: match outcome {
                        Err(refusal) => refusal,
                        Ok(_) => refused(
                            "RequestNotApplied",
                            "the request is all-or-nothing and another item was refused; \
                             nothing was applied"
                                .to_owned(),
                        ),
                    },
                })
                .collect(),
            undo_step: None,
        });
    }
    // Apply in request order, then project the store once.
    let revision = context.session.revision();
    let mut results = Vec::with_capacity(request.items.len());
    {
        let (store, _) = context.session.staging_parts();
        for (item, overlay) in request.items.iter().zip(parsed.into_iter().flatten()) {
            let key = overlay.key.clone();
            let outcome = match store.stage(context.plugin_id, overlay) {
                Ok(count) => OpItemOutcome::Applied {
                    summary_json: serde_json::json!({
                        "key": key,
                        "rev": revision,
                        "overlays": count,
                    })
                    .to_string(),
                },
                Err(reason) => refused("OverlayTooLarge", reason),
            };
            results.push(OpItemResult {
                item_id: item.item_id,
                outcome,
            });
        }
    }
    project(context);
    Ok(OpResponse {
        request_id: request.request_id,
        results,
        undo_step: None,
    })
}

/// Serves `entity.stage_discard@1`: `{"key": string}` discards one overlay,
/// `{"all": true}` discards the calling plugin's whole set. Discarding an
/// unknown key is refused with a reason and nothing changes.
pub(crate) fn entity_stage_discard(
    context: &mut OpContext<'_, '_>,
    request: &OpRequest,
) -> Result<OpResponse, String> {
    match ops::check_registry_rules(request) {
        Ok(None) => {}
        Ok(Some(refusal)) => return Ok(refusal),
        Err(message) => return Err(message),
    }
    let mut results = Vec::with_capacity(request.items.len());
    {
        let (store, _) = context.session.staging_parts();
        for item in &request.items {
            results.push(OpItemResult {
                item_id: item.item_id,
                outcome: discard_item(store, context.plugin_id, &item.args_json),
            });
        }
    }
    project(context);
    Ok(OpResponse {
        request_id: request.request_id,
        results,
        undo_step: None,
    })
}

/// The overlay one stage item describes, or its refusal.
fn stage_item(context: &OpContext<'_, '_>, args_json: &str) -> Result<StagedOverlay, OpItemOutcome> {
    let Ok(map) = serde_json::from_str::<serde_json::Value>(args_json) else {
        return Err(refused(
            "InvalidRequest",
            "the item's arguments are not a JSON object".to_owned(),
        ));
    };
    let Some(map) = map.as_object() else {
        return Err(refused(
            "InvalidRequest",
            "the item's arguments are not a JSON object".to_owned(),
        ));
    };
    let unknown: Vec<&String> = map
        .keys()
        .filter(|key| {
            !matches!(
                key.as_str(),
                "key" | "wires" | "kind" | "ref" | "expected_rev"
            )
        })
        .collect();
    if !unknown.is_empty() {
        return Err(refused(
            "InvalidRequest",
            format!(
                "stage takes no argument keys but \"key\", \"wires\", \"kind\", \"ref\" and \
                 \"expected_rev\" (first unknown: {:?})",
                unknown[0]
            ),
        ));
    }
    let Some(key) = map.get("key").and_then(serde_json::Value::as_str) else {
        return Err(refused(
            "InvalidRequest",
            "stage takes \"key\" as the overlay's text key".to_owned(),
        ));
    };
    let key_chars = key.chars().count();
    if key.is_empty() || key_chars > ops::MAX_STAGE_KEY_CHARS {
        return Err(refused(
            "InvalidRequest",
            format!(
                "the overlay key carries {key_chars} characters; it takes 1 to {}",
                ops::MAX_STAGE_KEY_CHARS
            ),
        ));
    }
    let (wires, bytes) = staged_wires(map)?;
    let (kind, handle) = staged_target(context, map)?;
    let expected_rev = match map.get("expected_rev") {
        None => None,
        Some(value) => match value.as_u64() {
            Some(rev) => Some(rev),
            None => {
                return Err(refused(
                    "InvalidRequest",
                    "stage takes \"expected_rev\" as the revision the preview was computed from"
                        .to_owned(),
                ));
            }
        },
    };
    Ok(StagedOverlay {
        key: key.to_owned(),
        kind,
        handle,
        expected_rev,
        wires,
        bytes,
        staged_at: std::time::Instant::now(),
    })
}

/// The wires of a stage item and the length of their JSON.
fn staged_wires(
    map: &serde_json::Map<String, serde_json::Value>,
) -> Result<(Vec<PreviewWire>, usize), OpItemOutcome> {
    let Some(wires_json) = map.get("wires").and_then(serde_json::Value::as_array) else {
        return Err(refused(
            "InvalidRequest",
            "stage takes \"wires\" as a list of preview wires".to_owned(),
        ));
    };
    if wires_json.len() > ops::MAX_STAGE_WIRES {
        return Err(refused(
            "TooManyWires",
            format!(
                "the overlay carries {} wires; the cap is {}",
                wires_json.len(),
                ops::MAX_STAGE_WIRES
            ),
        ));
    }
    let mut wires = Vec::with_capacity(wires_json.len());
    for wire in wires_json {
        match serde_json::from_value::<PreviewWire>(wire.clone()) {
            // An overlay is drawn from wires only.
            Ok(PreviewWire::Entity(_)) => {
                return Err(refused(
                    "InvalidWire",
                    "a staged wire is a polyline, circle or arc, not an entity".to_owned(),
                ));
            }
            Ok(wire) => {
                if !wire_finite(&wire) {
                    return Err(refused(
                        "InvalidWire",
                        "a staged wire carries a non-finite number".to_owned(),
                    ));
                }
                wires.push(wire);
            }
            Err(_) => {
                return Err(refused(
                    "InvalidWire",
                    "a staged wire is not a preview wire (polyline, circle or arc)".to_owned(),
                ));
            }
        }
    }
    if wires.is_empty() {
        return Err(refused("InvalidRequest", "stage takes at least one wire".to_owned()));
    }
    let bytes = serde_json::to_string(wires_json)
        .map(|text| text.len())
        .unwrap_or(0);
    Ok((wires, bytes))
}

/// The object a stage item previews, when it names one.
fn staged_target(
    context: &OpContext<'_, '_>,
    map: &serde_json::Map<String, serde_json::Value>,
) -> Result<(Option<String>, Option<Handle>), OpItemOutcome> {
    // The optional context: a kind the registry serves, a handle of that
    // kind, and the revision the preview was computed from. Recognizing
    // them costs no read grant (no record is decoded).
    match (map.get("kind"), map.get("ref")) {
        (None, None) => Ok((None, None)),
        (kind, reference) => {
            let Some(kind) = kind.and_then(serde_json::Value::as_str) else {
                return Err(refused(
                    "InvalidRequest",
                    "stage takes \"kind\" as the registry kind the preview is staged against"
                        .to_owned(),
                ));
            };
            let Some(reference) = reference.and_then(serde_json::Value::as_str) else {
                return Err(refused(
                    "InvalidRequest",
                    "stage takes \"ref\" as hexadecimal handle text".to_owned(),
                ));
            };
            let Some(parsed_ref) = crate::plugin::reads::parse_handle(reference) else {
                return Err(refused(
                    "InvalidRequest",
                    "stage takes \"ref\" as hexadecimal handle text".to_owned(),
                ));
            };
            let served =
                crate::plugin::reads::kind_of_handle(context.session.document(), parsed_ref)
                    .map(|served| served.id)
                    .unwrap_or("");
            if served != kind {
                return Err(refused(
                    "UnknownHandle",
                    format!("the staged ref names kind {served:?}, not the named kind {kind:?}"),
                ));
            }
            Ok((Some(kind.to_owned()), Some(parsed_ref)))
        }
    }
}

fn refused(code: &str, message: String) -> OpItemOutcome {
    OpItemOutcome::Rejected {
        code: code.to_owned(),
        message,
        field_errors: Vec::new(),
    }
}

/// The verdict on one discard item.
fn discard_item(store: &mut PluginOverlayStore, plugin: &str, args_json: &str) -> OpItemOutcome {
    let Ok(map) = serde_json::from_str::<serde_json::Value>(args_json) else {
        return refused(
            "InvalidRequest",
            "the item's arguments are not a JSON object".to_owned(),
        );
    };
    let Some(map) = map.as_object() else {
        return refused(
            "InvalidRequest",
            "the item's arguments are not a JSON object".to_owned(),
        );
    };
    let unknown: Vec<&String> = map
        .keys()
        .filter(|key| !matches!(key.as_str(), "key" | "all"))
        .collect();
    if !unknown.is_empty() {
        return refused(
            "InvalidRequest",
            format!(
                "stage_discard takes no argument keys but \"key\" and \"all\" (first unknown: {:?})",
                unknown[0]
            ),
        );
    }
    let all = matches!(map.get("all"), Some(serde_json::Value::Bool(true)));
    let key = map.get("key").and_then(serde_json::Value::as_str);
    if !all && key.is_none() {
        return refused(
            "InvalidRequest",
            "stage_discard takes \"key\" or \"all\": true".to_owned(),
        );
    }
    if all && key.is_some() {
        return refused(
            "InvalidRequest",
            "stage_discard takes \"key\" or \"all\", not both".to_owned(),
        );
    }
    match store.discard(plugin, key) {
        Ok(removed) => OpItemOutcome::Applied {
            summary_json: serde_json::json!({ "removed": removed }).to_string(),
        },
        Err(reason) => refused("UnknownKey", reason),
    }
}

/// Whether every number of a staged wire is finite.
fn wire_finite(wire: &PreviewWire) -> bool {
    let finite = |values: &[f64]| values.iter().all(|value| value.is_finite());
    match wire {
        PreviewWire::Polyline { points, .. } => points.iter().all(|point| finite(point)),
        PreviewWire::Circle { center, radius, .. } => finite(center) && radius.is_finite(),
        PreviewWire::Arc {
            center,
            radius,
            start_angle_rad,
            end_angle_rad,
            ..
        } => {
            finite(center)
                && radius.is_finite()
                && start_angle_rad.is_finite()
                && end_angle_rad.is_finite()
        }
        PreviewWire::Entity(_) => true,
    }
}

/// Re-projects the tab's scene from the overlay store.
fn project(context: &mut OpContext<'_, '_>) {
    let (store, scene) = context.session.staging_parts();
    scene.set_plugin_overlay_wires(store.wires());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn overlay(key: &str, points: &[[f64; 3]]) -> StagedOverlay {
        StagedOverlay {
            key: key.to_owned(),
            kind: None,
            handle: None,
            expected_rev: None,
            wires: vec![PreviewWire::Polyline {
                points: points.to_vec(),
                color: None,
            }],
            bytes: 64,
            staged_at: std::time::Instant::now(),
        }
    }

    /// P5's store half: any sequence of stage, re-stage, discard and
    /// teardown leaves the set exactly what the calls say — a re-stage
    /// replaces, a discard of one key keeps the others, discarding an
    /// unknown key refuses, and `all` empties the plugin's set only.
    #[test]
    fn stage_restage_and_discard_follow_the_calls() {
        let mut store = PluginOverlayStore::default();
        store.stage("p", overlay("a", &[[0.0; 3]; 2])).unwrap();
        store.stage("p", overlay("b", &[[1.0; 3]; 2])).unwrap();
        assert_eq!(store.count("p"), 2);
        // A re-stage under the same key replaces, never duplicates.
        store.stage("p", overlay("a", &[[9.0; 3]; 2])).unwrap();
        assert_eq!(store.count("p"), 2);
        assert!(!store.wires().is_empty());
        // One key out, the other stays.
        assert_eq!(store.discard("p", Some("a")).unwrap(), 1);
        assert_eq!(store.count("p"), 1);
        // An unknown key refuses with a reason and changes nothing.
        let error = store.discard("p", Some("a")).unwrap_err();
        assert!(error.contains("holds no overlay"), "{error}");
        assert_eq!(store.count("p"), 1);
        // `all` empties only the calling plugin's set.
        store.stage("q", overlay("a", &[[0.0; 3]; 2])).unwrap();
        assert_eq!(store.discard("p", None).unwrap(), 1);
        assert_eq!(store.count("p"), 0);
        assert_eq!(store.count("q"), 1);
        assert!(!store.is_empty());
        assert_eq!(store.discard("q", None).unwrap(), 1);
        assert!(store.is_empty());
    }

    /// The overlay cap: the 65th distinct key for one plugin is refused
    /// with a reason; a re-stage under a held key still fits.
    #[test]
    fn the_overlay_cap_refuses_the_65th_key_with_a_reason() {
        let mut store = PluginOverlayStore::default();
        for index in 0..ops::MAX_STAGE_OVERLAYS {
            store
                .stage("p", overlay(&format!("k{index}"), &[[0.0; 3]; 2]))
                .expect("under the cap each key stages");
        }
        let error = store
            .stage("p", overlay("over", &[[0.0; 3]; 2]))
            .unwrap_err();
        assert!(error.contains("cap is"), "{error}");
        // A re-stage under a held key replaces and fits.
        store
            .stage("p", overlay("k0", &[[7.0; 3]; 2]))
            .expect("a re-stage replaces its key");
        // Another plugin's set is capped on its own.
        store
            .stage("q", overlay("over", &[[0.0; 3]; 2]))
            .expect("another plugin's cap is its own");
    }

    /// The byte cap: an overlay over the boundary's per-overlay bytes is
    /// refused with a reason.
    #[test]
    fn an_overlay_over_the_byte_cap_is_refused() {
        let mut store = PluginOverlayStore::default();
        let mut huge = overlay("huge", &[[0.0; 3]; 2]);
        huge.bytes = ops::MAX_STAGE_OVERLAY_BYTES + 1;
        let error = store.stage("p", huge).unwrap_err();
        assert!(error.contains("per-overlay cap"), "{error}");
        assert_eq!(store.count("p"), 0);
    }

    /// The settle deadline: an overlay not re-staged within
    /// `STAGE_MAX_AGE_MS` is torn down; a re-staged one ages from its
    /// re-stage; a dead plugin's set goes whole.
    #[test]
    fn the_deadline_and_the_reaper_tear_overlays_down() {
        let mut store = PluginOverlayStore::default();
        store.stage("p", overlay("a", &[[0.0; 3]; 2])).unwrap();
        store.stage("gone", overlay("b", &[[0.0; 3]; 2])).unwrap();
        // Nothing changes before the deadline.
        assert!(!store.sweep_deadline(std::time::Instant::now()));
        assert_eq!(store.count("p"), 1);
        // Past the deadline every stale overlay goes.
        let after =
            std::time::Instant::now() + std::time::Duration::from_millis(ops::STAGE_MAX_AGE_MS + 1);
        assert!(store.sweep_deadline(after));
        assert_eq!(store.count("p"), 0);
        // A dead plugin's whole set goes with it.
        store.stage("gone", overlay("c", &[[0.0; 3]; 2])).unwrap();
        assert!(store.retain_alive(|plugin| plugin != "gone"));
        assert_eq!(store.count("gone"), 0);
        // A survivor's set is untouched.
        store.stage("p", overlay("a", &[[0.0; 3]; 2])).unwrap();
        assert!(!store.retain_alive(|_| true));
        assert_eq!(store.count("p"), 1);
    }
}
