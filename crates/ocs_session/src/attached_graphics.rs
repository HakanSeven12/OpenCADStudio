//! Graphics plugins show with existing objects (plugin API v89, #5750).
//!
//! An application that keeps its marks in the data of an ordinary object (an
//! elevation mark on a polyline, say) has a plugin work the marks out; the
//! host draws them as part of that object. They are display state of the open
//! drawing: never saved, no undo step, and gone with the drawing or the plugin.

use document::entities::EntityCommon;
use document::types::{LineWeight, Transform, Vector3};
use document::{EntityType, Handle};
use rustc_hash::FxHashMap;
use std::collections::BTreeMap;

/// What one plugin shows with one object.
#[derive(Clone, Debug)]
pub struct AttachedGraphics {
    /// The parts as entities; the layer, colour and the rest of their common
    /// data come from the object when they are drawn.
    pub parts: Vec<(EntityType, PartLook)>,
    /// The parts in place of those in views of these annotation scales, each
    /// as the drawing units a paper unit is there (API v107, #6054).
    pub scaled: Vec<(f64, Vec<(EntityType, PartLook)>)>,
    /// Where the parts hang when they are given in paper units: they are
    /// drawn about this point, times the annotation scale of the view.
    pub paper_anchor: Option<Vector3>,
    /// The parts stand in for the object's own drawing (API v100, #5868).
    pub replaces: bool,
    /// The request the parts came from: the same one again changes nothing.
    pub source: String,
}

impl AttachedGraphics {
    /// Whether a part hides what lies under the object (API v106, #5990).
    fn masks(&self) -> bool {
        let mut lists = std::iter::once(&self.parts).chain(self.scaled.iter().map(|(_, p)| p));
        lists.any(|parts| parts.iter().any(|(part, _)| matches!(part, EntityType::Wipeout(_))))
    }

    /// Whether views of other annotation scales show it in another way.
    fn follows_scale(&self) -> bool {
        self.paper_anchor.is_some() || !self.scaled.is_empty()
    }

    /// What a view of the annotation scale `scale` shows.
    fn parts_at(&self, scale: f64) -> &[(EntityType, PartLook)] {
        let of = |(own, _): &&(f64, _)| (own - scale).abs() <= 1e-5 * own;
        self.scaled.iter().find(of).map_or(&self.parts, |(_, parts)| parts)
    }

    /// How many parts there are, those for the scales counted.
    pub fn count(&self) -> usize {
        self.parts.len() + self.scaled.iter().map(|(_, parts)| parts.len()).sum::<usize>()
    }
}

/// What a part has of its own; `None` is as the object has it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PartLook {
    /// A colour index.
    pub color: Option<u8>,
    /// How wide its lines are (API v107, #6046).
    pub line_weight: Option<LineWeight>,
}

/// Every plugin's graphics in one drawing, by plugin and object.
#[derive(Clone, Debug, Default)]
pub struct AttachedStore {
    plugins: BTreeMap<String, FxHashMap<Handle, AttachedGraphics>>,
    /// A mask came, went or changed since [`Self::take_masks_changed`].
    masks_changed: bool,
    /// Whether anything shown differs between annotation scales.
    follows_scale: bool,
}

impl AttachedStore {
    pub fn is_empty(&self) -> bool {
        self.plugins.values().all(FxHashMap::is_empty)
    }

    pub fn has(&self, owner: Handle) -> bool {
        self.plugins.values().any(|owners| owners.contains_key(&owner))
    }

    /// The objects shown with a mask, with whether one is in paper units.
    pub fn masked(&self) -> impl Iterator<Item = (Handle, bool)> + '_ {
        self.plugins.values().flatten().filter(|(_, graphics)| graphics.masks()).map(
            |(owner, graphics)| (*owner, graphics.follows_scale()),
        )
    }

    /// Whether a mask is shown with `owner`.
    pub fn masks_with(&self, owner: Handle) -> bool {
        self.plugins
            .values()
            .any(|owners| owners.get(&owner).is_some_and(AttachedGraphics::masks))
    }

    /// Whether the masks changed since the last call.
    pub fn take_masks_changed(&mut self) -> bool {
        std::mem::take(&mut self.masks_changed)
    }

    /// Whether views of different annotation scales show different graphics.
    pub fn follows_scale(&self) -> bool {
        self.follows_scale
    }

    /// Whether what is shown with `owner` differs between annotation scales.
    pub fn follows_scale_with(&self, owner: Handle) -> bool {
        self.follows_scale
            && self
                .plugins
                .values()
                .any(|owners| owners.get(&owner).is_some_and(AttachedGraphics::follows_scale))
    }

    fn look_for_scales(&mut self) {
        self.follows_scale =
            self.plugins.values().flat_map(FxHashMap::values).any(AttachedGraphics::follows_scale);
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
                .map(|(_, graphics)| graphics.count())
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
                let masks = graphics.masks();
                let follows = graphics.follows_scale();
                let held = owners.insert(owner, graphics);
                self.masks_changed |= masks || held.as_ref().is_some_and(AttachedGraphics::masks);
                if follows {
                    self.follows_scale = true;
                } else if held.is_some_and(|held| held.follows_scale()) {
                    self.look_for_scales();
                }
                true
            }
            None => {
                let held = self.plugins.get_mut(plugin).and_then(|owners| owners.remove(&owner));
                self.masks_changed |= held.as_ref().is_some_and(AttachedGraphics::masks);
                if held.as_ref().is_some_and(AttachedGraphics::follows_scale) {
                    self.look_for_scales();
                }
                held.is_some()
            }
        }
    }

    /// Takes away everything `plugin` shows; the objects that showed it.
    pub fn clear(&mut self, plugin: &str) -> Vec<Handle> {
        let owners = self.plugins.remove(plugin).unwrap_or_default();
        self.masks_changed |= owners.values().any(AttachedGraphics::masks);
        self.look_for_scales();
        owners.into_keys().collect()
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
                graphics.parts_at(scale).iter().map(move |(part, look)| {
                    let mut part = part.clone();
                    *part.common_mut() = common.clone();
                    if let Some(weight) = look.line_weight {
                        part.common_mut().line_weight = weight;
                    }
                    if let Some(index) = look.color {
                        let own = part.common_mut();
                        own.color = document::types::Color::Index(index);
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
