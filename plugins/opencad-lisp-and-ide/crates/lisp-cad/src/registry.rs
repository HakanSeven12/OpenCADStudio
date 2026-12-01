//! Cross-platform emulated registry store for `vl-registry-*` functions.
//!
//! Emulates hierarchical registry keys and typed values in a portable JSON tree
//! rather than touching the host OS registry, keeping behavior identical across
//! Windows, macOS, and Linux.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::bridge::DxfValue;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum RegistryValue {
    Int(i64),
    Real(f64),
    Str(String),
}

impl RegistryValue {
    pub fn from_dxf(val: &DxfValue) -> Self {
        match val {
            DxfValue::Int(n) => Self::Int(*n),
            DxfValue::Real(r) => Self::Real(*r),
            DxfValue::Str(s) => Self::Str(s.clone()),
            DxfValue::Point(p) => Self::Str(format!("{},{},{}", p[0], p[1], p[2])),
            DxfValue::Handle(h) => Self::Str(format!("{:X}", h)),
            DxfValue::XData(_) => Self::Str(String::new()),
        }
    }

    pub fn to_dxf(&self) -> DxfValue {
        match self {
            Self::Int(n) => DxfValue::Int(*n),
            Self::Real(r) => DxfValue::Real(*r),
            Self::Str(s) => DxfValue::Str(s.clone()),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RegistryNode {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub values: BTreeMap<String, RegistryValue>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub subkeys: BTreeMap<String, RegistryNode>,
}

/// Portable hierarchical key-value store matching standard CAD `vl-registry-*` semantics.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RegistryStore {
    #[serde(default, flatten)]
    pub root: RegistryNode,
}

fn split_key_path(key: &str) -> Vec<&str> {
    key.split(['\\', '/'])
        .map(str::trim)
        .filter(|seg| !seg.is_empty())
        .collect()
}

fn find_key_ci<'a, V>(map: &'a BTreeMap<String, V>, needle: &str) -> Option<&'a str> {
    map.keys()
        .find(|k| k.eq_ignore_ascii_case(needle))
        .map(String::as_str)
}

impl RegistryStore {
    pub fn load_from_file(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|raw| serde_json::from_str::<Self>(&raw).ok())
            .unwrap_or_default()
    }

    pub fn save_to_file(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("Failed to create registry directory: {e}"))?;
            }
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| format!("Failed to serialize registry store: {e}"))?;
        std::fs::write(path, json)
            .map_err(|e| format!("Failed to write registry file: {e}"))
    }

    fn get_node(&self, key: &str) -> Option<&RegistryNode> {
        let segments = split_key_path(key);
        if segments.is_empty() {
            return None;
        }
        let mut cur = &self.root;
        for seg in segments {
            let actual = find_key_ci(&cur.subkeys, seg)?.to_string();
            cur = cur.subkeys.get(&actual)?;
        }
        Some(cur)
    }

    fn get_node_mut(&mut self, key: &str) -> Option<&mut RegistryNode> {
        let segments = split_key_path(key);
        if segments.is_empty() {
            return None;
        }
        let mut cur = &mut self.root;
        for seg in segments {
            let actual = find_key_ci(&cur.subkeys, seg)?.to_string();
            cur = cur.subkeys.get_mut(&actual)?;
        }
        Some(cur)
    }

    fn ensure_node_mut(&mut self, key: &str) -> Result<&mut RegistryNode, String> {
        let segments = split_key_path(key);
        if segments.is_empty() {
            return Err("Registry key path cannot be empty".to_string());
        }
        let mut cur = &mut self.root;
        for seg in segments {
            let actual = find_key_ci(&cur.subkeys, seg)
                .map(str::to_string)
                .unwrap_or_else(|| seg.to_string());
            cur = cur.subkeys.entry(actual).or_default();
        }
        Ok(cur)
    }

    pub fn read(&self, key: &str, val_name: Option<&str>) -> Option<DxfValue> {
        let node = self.get_node(key)?;
        let target = val_name.unwrap_or("");
        let actual = find_key_ci(&node.values, target)?;
        node.values.get(actual).map(RegistryValue::to_dxf)
    }

    pub fn write(
        &mut self,
        key: &str,
        val_name: Option<&str>,
        val_data: Option<DxfValue>,
    ) -> Result<(), String> {
        let node = self.ensure_node_mut(key)?;
        match (val_name, val_data) {
            (None, None) => {
                // Create key only without clobbering any existing default value.
            }
            (name_opt, data_opt) => {
                let target = name_opt.unwrap_or("");
                let actual = find_key_ci(&node.values, target)
                    .map(str::to_string)
                    .unwrap_or_else(|| target.to_string());
                let stored = data_opt
                    .as_ref()
                    .map(RegistryValue::from_dxf)
                    .unwrap_or_else(|| RegistryValue::Str(String::new()));
                node.values.insert(actual, stored);
            }
        }
        Ok(())
    }

    pub fn delete(&mut self, key: &str, val_name: Option<&str>) -> bool {
        if let Some(vname) = val_name {
            let Some(node) = self.get_node_mut(key) else {
                return false;
            };
            let Some(actual) = find_key_ci(&node.values, vname).map(str::to_string) else {
                return false;
            };
            return node.values.remove(&actual).is_some();
        }

        let segments = split_key_path(key);
        if segments.is_empty() {
            return false;
        }
        let (parent_segs, leaf) = segments.split_at(segments.len() - 1);
        let mut parent = &mut self.root;
        for seg in parent_segs {
            let Some(actual) = find_key_ci(&parent.subkeys, seg).map(str::to_string) else {
                return false;
            };
            let Some(next) = parent.subkeys.get_mut(&actual) else {
                return false;
            };
            parent = next;
        }
        let Some(actual_leaf) = find_key_ci(&parent.subkeys, leaf[0]).map(str::to_string) else {
            return false;
        };
        // Standard CAD behavior: deleting a key succeeds only when it has no subkeys.
        if parent
            .subkeys
            .get(&actual_leaf)
            .is_some_and(|node| !node.subkeys.is_empty())
        {
            return false;
        }
        parent.subkeys.remove(&actual_leaf).is_some()
    }

    pub fn descendents(&self, key: &str, list_values: bool) -> Option<Vec<String>> {
        let node = self.get_node(key)?;
        if list_values {
            let names: Vec<String> = node.values.keys().cloned().collect();
            if names.is_empty() {
                None
            } else {
                Some(names)
            }
        } else {
            let names: Vec<String> = node.subkeys.keys().cloned().collect();
            if names.is_empty() {
                None
            } else {
                Some(names)
            }
        }
    }
}
