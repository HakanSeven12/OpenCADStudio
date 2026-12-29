//! Layers whose texts a plugin has drawn with a halo (plugin API v113), so
//! that they read over an aerial photo.
//!
//! What the plugin says of them is state of the open drawing: never saved, no
//! undo step, and gone with the drawing or the plugin.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// The layers whose texts have a halo, whatever case their names are in.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct HaloLayers(BTreeSet<String>);

impl HaloLayers {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn has(&self, layer: &str) -> bool {
        !self.0.is_empty() && self.0.contains(&layer.to_uppercase())
    }
}

/// The layers every plugin named in one drawing.
#[derive(Clone, Debug, Default)]
pub struct TextHalos {
    plugins: BTreeMap<String, HaloLayers>,
    layers: Arc<HaloLayers>,
}

impl TextHalos {
    /// The layers of all plugins together.
    pub fn layers(&self) -> &Arc<HaloLayers> {
        &self.layers
    }

    /// `plugin` wants a halo on the texts of `layers` and of no others. The
    /// layers whose texts are to be drawn again.
    pub fn set(&mut self, plugin: &str, layers: &[String]) -> Vec<String> {
        let layers = HaloLayers(layers.iter().map(|layer| layer.to_uppercase()).collect());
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
        let layers = HaloLayers(self.plugins.values().flat_map(|layers| layers.0.iter().cloned()).collect());
        let changed = layers.0.symmetric_difference(&self.layers.0).cloned().collect();
        self.layers = Arc::new(layers);
        changed
    }
}
