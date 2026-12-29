//! Objects a plugin raised only to show them at their true height in 3D
//! (plugin API v112): a map outline on its terrain.
//!
//! What the plugin says of them is state of the open drawing: never saved, no
//! undo step, and gone with the drawing or the plugin.

use document::{EntityType, Handle};
use rustc_hash::FxHashMap;
use std::collections::BTreeMap;

/// How far an object was raised, and where it lay when the plugin said so.
#[derive(Clone, Copy, Debug)]
struct Rise {
    by: f64,
    level: f64,
}

/// The raised objects of every plugin in one drawing.
#[derive(Clone, Debug, Default)]
pub struct Raised {
    plugins: BTreeMap<String, FxHashMap<Handle, Rise>>,
}

impl Raised {
    pub fn is_empty(&self) -> bool {
        self.plugins.values().all(FxHashMap::is_empty)
    }

    /// `plugin` raised `entity` by `by` along Z to where it is now; zero takes
    /// that back.
    pub fn set(&mut self, plugin: &str, entity: &EntityType, by: f64) {
        let objects = self.plugins.entry(plugin.to_owned()).or_default();
        let handle = entity.common().handle;
        if by == 0.0 {
            objects.remove(&handle);
        } else {
            objects.insert(handle, Rise { by, level: level(entity) });
        }
    }

    /// Forgets what `plugin` said.
    pub fn clear(&mut self, plugin: &str) {
        self.plugins.remove(plugin);
    }

    /// Forgets what plugins that are gone said.
    pub fn retain_alive(&mut self, alive: impl Fn(&str) -> bool) {
        self.plugins.retain(|plugin, _| alive(plugin));
    }

    /// How far `entity` stands above where it was drawn. Nothing once it left
    /// the height it was raised to: an undo put it back, or it was moved.
    pub fn rise_of(&self, entity: &EntityType) -> f64 {
        let handle = entity.common().handle;
        self.plugins
            .values()
            .filter_map(|objects| objects.get(&handle))
            .find(|rise| (level(entity) - rise.level).abs() <= 1.0e-6)
            .map_or(0.0, |rise| rise.by)
    }
}

fn level(entity: &EntityType) -> f64 {
    entity.as_entity().bounding_box().min.z
}
