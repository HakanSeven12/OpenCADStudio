//! What the server remembers per MCP client: captured snapshots, pyramid
//! tiles and layout manifests, addressed by `cad://` URIs. Captures are
//! never shared across clients. Retention is bounded by count
//! ([`MAX_STORED_SNAPSHOTS`]/[`MAX_STORED_TILES`]) and by bytes
//! ([`MAX_SNAPSHOT_BYTES`]/[`MAX_TILE_BYTES`]), oldest-first either way.

use crate::util::iso8601_now;
use serde_json::{Value, json};
use std::collections::{HashMap, VecDeque};
#[derive(Clone, Debug)]
pub(crate) struct CachedSnapshot {
    pub(crate) session_id: String,
    pub(crate) hash: String,
    pub(crate) created_at: String,
    pub(crate) mime_type: String,
    pub(crate) data_base64: String,
    pub(crate) bytes_len: usize,
    pub(crate) metadata: Value,
}

pub(crate) fn encode_uri_segment(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for &b in s.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub(crate) fn decode_uri_segment(s: &str) -> Option<String> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return None;
            }
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok()?;
            let val = u8::from_str_radix(hex, 16).ok()?;
            out.push(val);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// What the MCP server remembers for each client (HTTP session or stdio):
/// captures, tiles and manifests are never shared across clients.
#[derive(Default)]
pub(crate) struct ResourceStore {
    pub(crate) clients: HashMap<String, ClientResources>,
}

impl ResourceStore {
    pub(crate) fn for_client(&mut self, client: &str) -> &mut ClientResources {
        self.clients.entry(client.to_string()).or_default()
    }

    pub(crate) fn of_client(&self, client: &str) -> Option<&ClientResources> {
        self.clients.get(client)
    }

    pub(crate) fn get_by_uri(&self, client: &str, uri: &str) -> Option<&CachedSnapshot> {
        self.of_client(client)?.get_by_uri(uri)
    }

    pub(crate) fn find_snapshot(
        &self,
        client: &str,
        id: &str,
        session_id: Option<&str>,
    ) -> Result<&CachedSnapshot, String> {
        match self.of_client(client) {
            Some(resources) => resources.find_snapshot(id, session_id),
            None => Err(format!("Cached capture not found for '{id}'")),
        }
    }

    pub(crate) fn get_layout_manifest(&self, client: &str, session_id: &str, layout: &str) -> Option<&Value> {
        self.of_client(client)?.get_layout_manifest(session_id, layout)
    }

    pub(crate) fn latest_snapshot(&self, client: &str, session_id: &str) -> Option<&CachedSnapshot> {
        let resources = self.of_client(client)?;
        resources.snapshots.get(resources.latest.get(session_id)?)
    }

    /// The newest snapshot of `client` that `matches`, in capture order.
    pub(crate) fn latest_snapshot_where(
        &self,
        client: &str,
        mut matches: impl FnMut(&CachedSnapshot) -> bool,
    ) -> Option<&CachedSnapshot> {
        let resources = self.of_client(client)?;
        resources
            .order
            .iter()
            .rev()
            .filter_map(|uri| resources.snapshots.get(uri))
            .find(|snapshot| matches(snapshot))
    }

    pub(crate) fn pyramid_manifest(&self, client: &str, session_id: &str) -> Option<&Value> {
        self.of_client(client)?.pyramid_manifests.get(session_id)
    }

    pub(crate) fn has_pyramid_manifest(&self, client: &str, session_id: &str) -> bool {
        self.of_client(client)
            .is_some_and(|resources| resources.pyramid_manifests.contains_key(session_id))
    }

    /// Drop everything retained for `client` (its HTTP session expired).
    pub(crate) fn remove_client(&mut self, client: &str) {
        self.clients.remove(client);
    }

    pub(crate) fn list_resources(&self, client: &str, active_session_ids: &[String]) -> Vec<Value> {
        self.of_client(client)
            .map(|resources| resources.list_resources(active_session_ids))
            .unwrap_or_default()
    }
}

/// The single-client form the tests use: they exercise one captured client.
#[cfg(test)]
impl ResourceStore {
    pub(crate) fn insert(
        &mut self,
        session_id: &str,
        hash: &str,
        data_base64: String,
        bytes_len: usize,
        metadata: Value,
    ) -> String {
        self.for_client("stdio")
            .insert(session_id, hash, data_base64, bytes_len, metadata)
    }

#[allow(clippy::too_many_arguments)]
    pub(crate) fn insert_tile(
        &mut self,
        session_id: &str,
        level: u32,
        x: u32,
        y: u32,
        data_base64: String,
        bytes_len: usize,
        metadata: Value,
    ) -> String {
        self.for_client("stdio")
            .insert_tile(session_id, level, x, y, data_base64, bytes_len, metadata)
    }

#[allow(clippy::too_many_arguments)]
    pub(crate) fn insert_tile_for_layout(
        &mut self,
        session_id: &str,
        layout: Option<&str>,
        level: u32,
        x: u32,
        y: u32,
        data_base64: String,
        bytes_len: usize,
        metadata: Value,
    ) -> String {
        self.for_client("stdio").insert_tile_for_layout(
            session_id,
            layout,
            level,
            x,
            y,
            data_base64,
            bytes_len,
            metadata,
        )
    }

    pub(crate) fn insert_pyramid_manifest(&mut self, session_id: &str, manifest: Value) -> String {
        self.for_client("stdio")
            .insert_pyramid_manifest(session_id, manifest)
    }

    pub(crate) fn insert_layout_manifest(
        &mut self,
        session_id: &str,
        layout: &str,
        manifest: Value,
    ) -> String {
        self.for_client("stdio")
            .insert_layout_manifest(session_id, layout, manifest)
    }
}

#[derive(Default)]
pub(crate) struct ClientResources {
    pub(crate) snapshots: HashMap<String, CachedSnapshot>,
    pub(crate) order: VecDeque<String>,
    pub(crate) latest: HashMap<String, String>,
    pub(crate) tiles: HashMap<String, CachedSnapshot>,
    pub(crate) tile_order: VecDeque<String>,
    pub(crate) pyramid_manifests: HashMap<String, Value>,
    pub(crate) layout_manifests: HashMap<(String, String), Value>,
}

const MAX_STORED_SNAPSHOTS: usize = 32;
const MAX_STORED_TILES: usize = 64;

/// Per-client byte budgets, on top of the count caps above: the counts
/// alone would let 32 full-size captures (each base64-inflated in memory)
/// grow without bound in a long-lived HTTP server. Accounting uses the
/// semantic `bytes_len` (stored base64 is ~4/3 of that, absorbed by the
/// generous bound); eviction is oldest-first, exactly like the counts.
const MAX_SNAPSHOT_BYTES: usize = 256 * 1024 * 1024;
const MAX_TILE_BYTES: usize = 256 * 1024 * 1024;

impl ClientResources {
    pub(crate) fn insert(
        &mut self,
        session_id: &str,
        hash: &str,
        data_base64: String,
        bytes_len: usize,
        metadata: Value,
    ) -> String {
        self.insert_with_latest(session_id, hash, data_base64, bytes_len, metadata, true)
    }

    pub(crate) fn insert_with_latest(
        &mut self,
        session_id: &str,
        hash: &str,
        data_base64: String,
        bytes_len: usize,
        metadata: Value,
        update_latest: bool,
    ) -> String {
        let uri = format!("cad://session/{session_id}/snapshot/{hash}.png");
        let now = iso8601_now();
        let snapshot = CachedSnapshot {
            session_id: session_id.to_string(),
            hash: hash.to_string(),
            created_at: now,
            mime_type: "image/png".to_string(),
            data_base64,
            bytes_len,
            metadata,
        };

        if !self.snapshots.contains_key(&uri) {
            if self.order.len() >= MAX_STORED_SNAPSHOTS {
                if let Some(oldest) = self.order.pop_front() {
                    self.snapshots.remove(&oldest);
                }
            }
            self.order.push_back(uri.clone());
        }
        self.snapshots.insert(uri.clone(), snapshot);
        if update_latest {
            self.latest.insert(session_id.to_string(), uri.clone());
        }
        self.evict_snapshots_to_budget();
        uri
    }

    /// Oldest-first eviction until the snapshots fit the byte budget.
    /// A `latest` pointer to an evicted snapshot dangles harmlessly:
    /// lookups go through `snapshots.get`, which then misses.
    fn evict_snapshots_to_budget(&mut self) {
        let mut total: usize = self.snapshots.values().map(|s| s.bytes_len).sum();
        while total > MAX_SNAPSHOT_BYTES {
            let Some(oldest) = self.order.pop_front() else {
                break;
            };
            if let Some(evicted) = self.snapshots.remove(&oldest) {
                total = total.saturating_sub(evicted.bytes_len);
            }
        }
    }

    /// Oldest-first eviction until the tiles fit the byte budget.
    fn evict_tiles_to_budget(&mut self) {
        let mut total: usize = self.tiles.values().map(|s| s.bytes_len).sum();
        while total > MAX_TILE_BYTES {
            let Some(oldest) = self.tile_order.pop_front() else {
                break;
            };
            if let Some(evicted) = self.tiles.remove(&oldest) {
                total = total.saturating_sub(evicted.bytes_len);
            }
        }
    }

    pub(crate) fn insert_tile_entry(
        &mut self,
        session_id: &str,
        uri: String,
        hash: String,
        data_base64: String,
        bytes_len: usize,
        metadata: Value,
    ) -> String {
        let now = iso8601_now();
        let snapshot = CachedSnapshot {
            session_id: session_id.to_string(),
            hash,
            created_at: now,
            mime_type: "image/png".to_string(),
            data_base64,
            bytes_len,
            metadata,
        };

        if !self.tiles.contains_key(&uri) {
            if self.tile_order.len() >= MAX_STORED_TILES {
                if let Some(oldest) = self.tile_order.pop_front() {
                    self.tiles.remove(&oldest);
                }
            }
            self.tile_order.push_back(uri.clone());
        }
        self.tiles.insert(uri.clone(), snapshot);
        self.evict_tiles_to_budget();
        uri
    }

#[allow(clippy::too_many_arguments)]
    pub(crate) fn insert_tile(
        &mut self,
        session_id: &str,
        level: u32,
        x: u32,
        y: u32,
        data_base64: String,
        bytes_len: usize,
        metadata: Value,
    ) -> String {
        let uri = format!("cad://session/{session_id}/tile/{level}/{x}/{y}.png");
        let hash = format!("tile-{level}-{x}-{y}");
        self.insert_tile_entry(session_id, uri, hash, data_base64, bytes_len, metadata)
    }

    pub(crate) fn tile_uri_for(session_id: &str, layout: Option<&str>, level: u32, x: u32, y: u32) -> String {
        match layout.map(str::trim).filter(|s| !s.is_empty()) {
            Some(lay) => {
                let enc = encode_uri_segment(lay);
                format!("cad://session/{session_id}/layout/{enc}/tile/{level}/{x}/{y}.png")
            }
            None => format!("cad://session/{session_id}/tile/{level}/{x}/{y}.png"),
        }
    }

    pub(crate) fn manifest_uri_for(session_id: &str, layout: Option<&str>) -> String {
        match layout.map(str::trim).filter(|s| !s.is_empty()) {
            Some(lay) => {
                let enc = encode_uri_segment(lay);
                format!("cad://session/{session_id}/layout/{enc}/pyramid/manifest.json")
            }
            None => format!("cad://session/{session_id}/pyramid/manifest.json"),
        }
    }

#[allow(clippy::too_many_arguments)]
    pub(crate) fn insert_tile_for_layout(
        &mut self,
        session_id: &str,
        layout: Option<&str>,
        level: u32,
        x: u32,
        y: u32,
        data_base64: String,
        bytes_len: usize,
        metadata: Value,
    ) -> String {
        match layout.map(str::trim).filter(|s| !s.is_empty()) {
            Some(lay) => {
                let enc = encode_uri_segment(lay);
                let uri = Self::tile_uri_for(session_id, Some(lay), level, x, y);
                let hash = format!("tile-{enc}-{level}-{x}-{y}");
                self.insert_tile_entry(session_id, uri, hash, data_base64, bytes_len, metadata)
            }
            None => self.insert_tile(session_id, level, x, y, data_base64, bytes_len, metadata),
        }
    }

    pub(crate) fn insert_pyramid_manifest(&mut self, session_id: &str, manifest: Value) -> String {
        let uri = format!("cad://session/{session_id}/pyramid/manifest.json");
        self.pyramid_manifests
            .insert(session_id.to_string(), manifest);
        uri
    }

    pub(crate) fn insert_layout_manifest(
        &mut self,
        session_id: &str,
        layout: &str,
        mut manifest: Value,
    ) -> String {
        let enc = encode_uri_segment(layout);
        let uri = Self::manifest_uri_for(session_id, Some(layout));
        if let Some(obj) = manifest.as_object_mut() {
            obj.insert("layout".into(), Value::String(layout.to_string()));
            obj.insert(
                "tile_uri_template".into(),
                Value::String(format!(
                    "cad://session/{session_id}/layout/{enc}/tile/{{level}}/{{x}}/{{y}}.png"
                )),
            );
        }
        self.layout_manifests.insert(
            (session_id.to_string(), layout.to_ascii_lowercase()),
            manifest,
        );
        uri
    }

    pub(crate) fn get_layout_manifest(&self, session_id: &str, layout: &str) -> Option<&Value> {
        self.layout_manifests
            .get(&(session_id.to_string(), layout.to_ascii_lowercase()))
    }

    pub(crate) fn get_by_uri(&self, uri: &str) -> Option<&CachedSnapshot> {
        if uri.ends_with("/snapshot/latest.png") {
            if let Some(session_id) = uri
                .strip_prefix("cad://session/")
                .and_then(|s| s.strip_suffix("/snapshot/latest.png"))
            {
                if let Some(target_uri) = self.latest.get(session_id) {
                    return self.snapshots.get(target_uri);
                }
            }
            return None;
        }
        if uri.contains("/tile/") {
            return self.tiles.get(uri);
        }
        self.snapshots.get(uri)
    }

    pub(crate) fn find_snapshot(
        &self,
        id: &str,
        session_id: Option<&str>,
    ) -> Result<&CachedSnapshot, String> {
        let trimmed = id.trim();
        if trimmed.is_empty() {
            return Err("Capture hash must not be empty".to_string());
        }
        if trimmed.starts_with("cad://") {
            return self
                .get_by_uri(trimmed)
                .ok_or_else(|| format!("Cached capture not found for URI '{trimmed}'"));
        }
        if trimmed.eq_ignore_ascii_case("latest") {
            if let Some(sid) = session_id {
                if let Some(uri) = self.latest.get(sid) {
                    if let Some(snap) = self.snapshots.get(uri) {
                        return Ok(snap);
                    }
                }
            }
            if self.latest.len() == 1 {
                if let Some(uri) = self.latest.values().next() {
                    if let Some(snap) = self.snapshots.get(uri) {
                        return Ok(snap);
                    }
                }
            }
            return Err("No latest capture available for this session".to_string());
        }
        // Exact hash match (preferring requested session if provided)
        if let Some(sid) = session_id {
            if let Some(snap) = self
                .snapshots
                .values()
                .find(|s| s.session_id == sid && s.hash.eq_ignore_ascii_case(trimmed))
            {
                return Ok(snap);
            }
        }
        if let Some(snap) = self
            .snapshots
            .values()
            .find(|s| s.hash.eq_ignore_ascii_case(trimmed))
        {
            return Ok(snap);
        }
        // Prefix match (>= 6 hex chars)
        if trimmed.len() >= 6 {
            let needle = trimmed.to_ascii_lowercase();
            let mut matches: Vec<&CachedSnapshot> = self
                .snapshots
                .values()
                .filter(|s| {
                    session_id.is_none_or(|sid| s.session_id == sid)
                        && s.hash.to_ascii_lowercase().starts_with(&needle)
                })
                .collect();
            if matches.is_empty() && session_id.is_some() {
                matches = self
                    .snapshots
                    .values()
                    .filter(|s| s.hash.to_ascii_lowercase().starts_with(&needle))
                    .collect();
            }
            if matches.len() == 1 {
                return Ok(matches[0]);
            }
            if matches.len() > 1 {
                return Err(format!(
                    "Capture hash prefix '{trimmed}' is ambiguous ({} matches)",
                    matches.len()
                ));
            }
        }
        Err(format!("Cached capture not found for hash '{trimmed}'"))
    }

    pub(crate) fn list_resources(&self, active_session_ids: &[String]) -> Vec<Value> {
        let mut list = Vec::new();
        for session_id in active_session_ids {
            list.push(json!({
                "uri": format!("cad://session/{session_id}/viewport.png"),
                "name": format!("Active Viewport ({session_id})"),
                "description": format!("Live render of the active drawing viewport for session {session_id}."),
                "mimeType": "image/png"
            }));
            list.push(json!({
                "uri": format!("cad://session/{session_id}/pyramid/manifest.json"),
                "name": format!("Pyramid Manifest ({session_id})"),
                "description": format!("Multiscale DeepZoom pyramidal tiling manifest for session {session_id}."),
                "mimeType": "application/json"
            }));
            let mut session_layouts: Vec<(&str, &Value)> = self
                .layout_manifests
                .iter()
                .filter_map(|((sess, key_layout), manifest)| {
                    (sess == session_id).then_some((key_layout.as_str(), manifest))
                })
                .collect();
            session_layouts.sort_by(|(a, _), (b, _)| a.cmp(b));
            for (key_layout, manifest) in session_layouts {
                let layout_name = manifest
                    .get("layout")
                    .and_then(Value::as_str)
                    .unwrap_or(key_layout);
                list.push(json!({
                    "uri": Self::manifest_uri_for(session_id, Some(layout_name)),
                    "name": format!("Layout Pyramid Manifest ({session_id}: {layout_name})"),
                    "description": format!("Multiscale DeepZoom pyramidal tiling manifest for session {session_id}, layout {layout_name}."),
                    "mimeType": "application/json"
                }));
            }
            if let Some(latest_uri) = self.latest.get(session_id) {
                if let Some(snap) = self.snapshots.get(latest_uri) {
                    list.push(json!({
                        "uri": format!("cad://session/{session_id}/snapshot/latest.png"),
                        "name": format!("Latest Capture ({session_id})"),
                        "description": format!("Most recent viewport capture ({} bytes, captured at {})", snap.bytes_len, snap.created_at),
                        "mimeType": "image/png"
                    }));
                }
            }
        }
        for uri in &self.order {
            if let Some(snap) = self.snapshots.get(uri) {
                list.push(json!({
                    "uri": uri,
                    "name": format!("Snapshot {}", &snap.hash[..snap.hash.len().min(8)]),
                    "description": format!("Captured frame for session {} ({} bytes, captured at {})", snap.session_id, snap.bytes_len, snap.created_at),
                    "mimeType": "image/png"
                }));
            }
        }
        for uri in &self.tile_order {
            if let Some(tile) = self.tiles.get(uri) {
                list.push(json!({
                    "uri": uri,
                    "name": format!("Tile {}", tile.hash),
                    "description": format!("Pyramidal tile for session {} ({} bytes)", tile.session_id, tile.bytes_len),
                    "mimeType": "image/png"
                }));
            }
        }
        list
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testsupport::*;
    #[test]
    fn snapshot_and_tile_byte_budgets_evict_oldest_first() {
        let mut resources = ResourceStore::default();
        // Fake `bytes_len` values: the budget accounts the semantic size,
        // so no giant allocations are needed to exercise eviction.
        let big = 200 * 1024 * 1024;
        let first = resources.insert("s1", "aaaa1111", "eA==".into(), big, json!({}));
        let second = resources.insert("s1", "bbbb2222", "eA==".into(), big, json!({}));
        let own = resources.of_client("stdio").unwrap();
        assert!(!own.snapshots.contains_key(&first));
        assert!(own.snapshots.contains_key(&second));

        let mut resources = ResourceStore::default();
        let first = resources.insert_tile("s1", 0, 0, 0, "eA==".into(), big, json!({}));
        let second = resources.insert_tile("s1", 1, 0, 0, "eA==".into(), big, json!({}));
        let own = resources.of_client("stdio").unwrap();
        assert!(!own.tiles.contains_key(&first));
        assert!(own.tiles.contains_key(&second));
    }

    #[test]
    fn the_uri_segment_codec_is_a_round_trip_and_never_panics() {
        let mut rng = Lcg(7);
        for _ in 0..2000 {
            let text = rng.text(24);
            assert_eq!(decode_uri_segment(&encode_uri_segment(&text)), Some(text));
            // Whatever an untrusted URI holds, decoding answers, it does not panic.
            let _ = decode_uri_segment(&rng.text(24));
        }
        for bad in ["%", "%2", "%zz", "%FF", "%C3"] {
            assert_eq!(decode_uri_segment(bad), None, "{bad:?}");
        }
    }
}
