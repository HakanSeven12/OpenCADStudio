//! Layers a plugin names for as long as the drawing is open: those whose texts
//! have a halo, so that they read over an aerial photo (plugin API v113), and
//! those hidden on the Model tab alone (v121).
//!
//! What the plugin says of them is state of the open drawing: never saved, no
//! undo step, and gone with the drawing or the plugin.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// Layers by name, whatever case the names are in.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct LayerNames(BTreeSet<String>);

impl LayerNames {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn has(&self, layer: &str) -> bool {
        !self.0.is_empty() && self.0.contains(&layer.to_uppercase())
    }
}

/// The layers every plugin named in one drawing.
#[derive(Clone, Debug, Default)]
pub struct PluginLayers {
    plugins: BTreeMap<String, LayerNames>,
    layers: Arc<LayerNames>,
}

impl PluginLayers {
    /// The layers of all plugins together.
    pub fn layers(&self) -> &Arc<LayerNames> {
        &self.layers
    }

    /// `plugin` names `layers` and no others. The layers that came or went.
    pub fn set(&mut self, plugin: &str, layers: &[String]) -> Vec<String> {
        let layers = LayerNames(layers.iter().map(|layer| layer.to_uppercase()).collect());
        if layers.is_empty() {
            self.plugins.remove(plugin);
        } else {
            self.plugins.insert(plugin.to_owned(), layers);
        }
        self.gather()
    }

    /// Forgets what plugins that are gone said, as [`Self::set`].
    pub fn retain_alive(&mut self, alive: impl Fn(&str) -> bool) -> Vec<String> {
        self.plugins.retain(|plugin, _| alive(plugin));
        self.gather()
    }

    fn gather(&mut self) -> Vec<String> {
        let layers = LayerNames(self.plugins.values().flat_map(|layers| layers.0.iter().cloned()).collect());
        let changed = layers.0.symmetric_difference(&self.layers.0).cloned().collect();
        self.layers = Arc::new(layers);
        changed
    }
}
