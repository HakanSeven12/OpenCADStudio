//! Graphics plugins show with existing objects (plugin API v89, #5750).
//!
//! An application that keeps its marks in the data of an ordinary object (an
//! elevation mark on a polyline, say) has a plugin work the marks out; the
//! host draws them as part of that object. They are display state of the open
//! drawing: never saved, no undo step, and gone with the drawing or the plugin.

use document::entities::EntityCommon;
use document::types::{Transform, Vector3};
use document::{EntityType, Handle};
use rustc_hash::FxHashMap;
use std::collections::BTreeMap;

/// What one plugin shows with one object.
#[derive(Clone, Debug)]
pub struct AttachedGraphics {
    /// The parts as entities; the layer, colour and the rest of their common
    /// data come from the object when they are drawn.
    pub parts: Vec<(EntityType, PartColor)>,
    /// Where the parts hang when they are given in paper units: they are
    /// drawn about this point, times the annotation scale of the view.
    pub paper_anchor: Option<Vector3>,
    /// The parts stand in for the object's own drawing (API v100, #5868).
    pub replaces: bool,
    /// The request the parts came from: the same one again changes nothing.
    pub source: String,
}

/// The colour index of a part, or the object's own colour.
pub type PartColor = Option<u8>;

/// Every plugin's graphics in one drawing, by plugin and object.
#[derive(Clone, Debug, Default)]
pub struct AttachedStore {
    plugins: BTreeMap<String, FxHashMap<Handle, AttachedGraphics>>,
}

impl AttachedStore {
    pub fn is_empty(&self) -> bool {
        self.plugins.values().all(FxHashMap::is_empty)
    }

    pub fn has(&self, owner: Handle) -> bool {
        self.plugins.values().any(|owners| owners.contains_key(&owner))
    }

    /// The plugin whose parts stand in for `owner`'s own drawing.
    pub fn replaced_by(&self, owner: Handle) -> Option<&str> {
        self.plugins
            .iter()
            .find(|(_, owners)| owners.get(&owner).is_some_and(|graphics| graphics.replaces))
            .map(|(plugin, _)| plugin.as_str())
    }

    /// How many objects carry graphics of `plugin`, and the parts of all of
    /// them but `except`.
    pub fn parts_of(&self, plugin: &str, except: &[Handle]) -> usize {
        self.plugins.get(plugin).map_or(0, |owners| {
            owners
                .iter()
                .filter(|(owner, _)| !except.contains(owner))
                .map(|(_, graphics)| graphics.parts.len())
                .sum()
        })
    }

    /// Replaces what `plugin` shows with `owner`; `None` takes it away.
    /// Whether anything changed.
    pub fn set(&mut self, plugin: &str, owner: Handle, graphics: Option<AttachedGraphics>) -> bool {
        match graphics {
            Some(graphics) => {
                let owners = self.plugins.entry(plugin.to_owned()).or_default();
                if owners.get(&owner).is_some_and(|held| held.source == graphics.source) {
                    return false;
                }
                owners.insert(owner, graphics);
                true
            }
            None => self
                .plugins
                .get_mut(plugin)
                .is_some_and(|owners| owners.remove(&owner).is_some()),
        }
    }

    /// Takes away everything `plugin` shows; the objects that showed it.
    pub fn clear(&mut self, plugin: &str) -> Vec<Handle> {
        self.plugins
            .remove(plugin)
            .map(|owners| owners.into_keys().collect())
            .unwrap_or_default()
    }

    /// Takes away the graphics of plugins that are gone; the objects that
    /// showed them.
    pub fn retain_alive(&mut self, alive: impl Fn(&str) -> bool) -> Vec<Handle> {
        let gone: Vec<String> =
            self.plugins.keys().filter(|plugin| !alive(plugin)).cloned().collect();
        gone.iter().flat_map(|plugin| self.clear(plugin)).collect()
    }

    /// What is shown with `owner`, as entities of its own handle, layer and
    /// properties, at the annotation scale `scale`.
    pub fn entities(&self, owner: &EntityCommon, scale: f64) -> Vec<EntityType> {
        let mut common = owner.clone();
        // Data and links of the object itself: a part has none of them.
        common.extended_data = Default::default();
        common.xdictionary_handle = None;
        common.reactors.clear();
        common.graphic_data = None;
        self.plugins
            .values()
            .filter_map(|owners| owners.get(&owner.handle))
            .flat_map(|graphics| {
                let place = graphics.paper_anchor.map(|anchor| {
                    Transform::from_scale(scale).then(&Transform::from_translation(anchor))
                });
                let common = &common;
                graphics.parts.iter().map(move |(part, color)| {
                    let mut part = part.clone();
                    *part.common_mut() = common.clone();
                    if let Some(index) = color {
                        let own = part.common_mut();
                        own.color = document::types::Color::Index(*index);
                        own.color_name = None;
                        own.color_book_handle = None;
                    }
                    if let Some(place) = &place {
                        part.apply_transform(place);
                    }
                    part
                })
            })
            .collect()
    }
}
