//! What the layer commands share for naming a layer: a click on an object
//! that shows it, and the *Name* step with the list of layers.

use crate::command::{CmdOption, PickInjection};
use crate::modules::insert::picker::{BlockPicker, MAX_SUGGESTIONS};
use document::Handle;

/// The layer of the object clicked last. In a block or an external reference
/// that is the layer that shows the clicked part.
#[derive(Default)]
pub struct ClickedLayer {
    layer: Option<(Handle, String)>,
    /// The object is a block reference, whose parts can show on layers of
    /// their own.
    reference: bool,
}

impl ClickedLayer {
    /// The layer of the click on `handle`, once.
    pub fn take(&mut self, handle: Handle) -> Option<String> {
        self.layer.take().filter(|(picked, _)| *picked == handle).map(|(_, layer)| layer)
    }
}

impl PickInjection for ClickedLayer {
    fn inject_before_entity_pick(&self) -> bool {
        true
    }

    fn inject_picked_entity(&mut self, entity: document::EntityType) {
        self.reference = matches!(entity, document::EntityType::Insert(_));
        let common = entity.common();
        self.layer = Some((common.handle, common.layer.clone()));
    }

    fn inject_picked_layer(&mut self, drawn_on: &str) {
        if let Some((_, layer)) = self.layer.as_mut().filter(|_| self.reference) {
            *layer = drawn_on.to_string();
        }
    }
}

/// The *Name* step: the layers as a list that narrows down while typing.
pub struct LayerNames {
    picker: BlockPicker,
    pub asking: bool,
}

impl LayerNames {
    pub fn new(names: Vec<String>) -> Self {
        Self {
            picker: BlockPicker::new(names, Default::default(), MAX_SUGGESTIONS),
            asking: false,
        }
    }

    pub fn ask(&mut self) {
        self.asking = true;
        self.picker.set_needle(String::new());
    }

    pub fn options(&self) -> Vec<CmdOption> {
        self.picker.filtered().iter().map(|name| CmdOption { source_label: None, label: name.clone(), keyword: name.clone() }).collect()
    }

    /// The list for what is typed so far; whether it changed.
    pub fn narrow(&mut self, input: &str) -> bool {
        let needle = input.trim();
        if !self.asking || needle == self.picker.needle() {
            return false;
        }
        self.picker.set_needle(needle.to_string());
        true
    }

    /// The layer typed or clicked in the list; the step ends when it exists.
    pub fn choose(&mut self, text: &str) -> Result<String, String> {
        let name = text.trim();
        let found = self
            .picker
            .contains_name(name)
            .ok_or_else(|| crate::tf!("No layer named \"{name}\".").into_owned())?;
        self.asking = false;
        Ok(found)
    }
}

/// Whether the typed word is the *Name* option.
pub fn is_name_option(text: &str) -> bool {
    let word = text.trim().trim_start_matches('_');
    word.eq_ignore_ascii_case("n") || word.eq_ignore_ascii_case("name")
}
