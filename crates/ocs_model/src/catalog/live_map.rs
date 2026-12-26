use document::objects::{Dictionary, DictionaryVariable, ObjectType};
use document::{Document, Handle};

pub use ocs_plugin_api::live_map::{MapKind, MapSource, MapTile, MapTileId, MAX_MAP_SOURCES, MAX_MAP_TILES};

const VARIABLES: &str = "AcDbVariableDictionary";
const GEOMAPMODE: &str = "GEOMAPMODE";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct GeoMapMode(i16);

impl GeoMapMode {
    pub const OFF: Self = Self(0);
    pub const AERIAL: Self = Self(1);
    pub const ROAD: Self = Self(2);
    pub const HYBRID: Self = Self(3);

    pub fn number(self) -> i16 {
        self.0
    }

    pub fn is_on(self) -> bool {
        self.0 > 0
    }

    pub fn kind(self) -> Option<MapKind> {
        match self {
            Self::AERIAL => Some(MapKind::Aerial),
            Self::ROAD => Some(MapKind::Road),
            Self::HYBRID => Some(MapKind::Hybrid),
            _ => None,
        }
    }

    pub fn of_viewport(document: &Document, viewport: Handle) -> Self {
        read(document, viewport).map_or(Self::OFF, Self)
    }

    pub fn store_in_viewport(self, document: &mut Document, viewport: Handle) {
        if self != Self::of_viewport(document, viewport) {
            write(document, viewport, self.0);
        }
    }
}

fn child(document: &Document, dictionary: Handle, key: &str) -> Option<Handle> {
    match document.objects.get(&dictionary)? {
        ObjectType::Dictionary(dictionary) => dictionary.get(key),
        _ => None,
    }
}

fn read(document: &Document, viewport: Handle) -> Option<i16> {
    let extension = document.extension_dictionary_handle(viewport)?;
    let variables = child(document, extension, VARIABLES)?;
    match document.objects.get(&child(document, variables, GEOMAPMODE)?)? {
        ObjectType::DictionaryVariable(variable) => variable.value.trim().parse().ok(),
        _ => None,
    }
}

fn write(document: &mut Document, viewport: Handle, mode: i16) {
    let extension = document.ensure_extension_dictionary(viewport);
    let variables = child(document, extension, VARIABLES).unwrap_or_else(|| {
        let handle = document.allocate_handle();
        let mut dictionary = Dictionary::new();
        dictionary.handle = handle;
        dictionary.owner = extension;
        add(document, extension, VARIABLES, ObjectType::Dictionary(dictionary), handle);
        handle
    });
    let value = mode.to_string();
    if let Some(ObjectType::DictionaryVariable(variable)) =
        child(document, variables, GEOMAPMODE).and_then(|handle| document.objects.get_mut(&handle))
    {
        variable.value = value;
        return;
    }
    let handle = document.allocate_handle();
    let mut variable = DictionaryVariable::new(GEOMAPMODE, &value);
    variable.handle = handle;
    variable.owner_handle = variables;
    add(document, variables, GEOMAPMODE, ObjectType::DictionaryVariable(variable), handle);
}

fn add(document: &mut Document, dictionary: Handle, key: &str, object: ObjectType, handle: Handle) {
    document.objects.insert(handle, object);
    if let Some(ObjectType::Dictionary(dictionary)) = document.objects.get_mut(&dictionary) {
        dictionary.add_entry(key, handle);
    }
}
