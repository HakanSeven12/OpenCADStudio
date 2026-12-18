//! CAD presentation only. The comparison snapshot keeps the original drawing role.
use document::{entities::EntityCommon, types::LineWeight, Document, EntityType};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LayerMode {
    #[default]
    Standard,
    Object,
    Current,
}

pub const OBJECT_LAYERS: [&str; 9] = [
    "IFC-WALL",
    "IFC-COLUMN",
    "IFC-SLAB",
    "IFC-DOOR",
    "IFC-WINDOW",
    "IFC-STAIR",
    "IFC-FURNITURE",
    super::TERRAIN_LAYER,
    "IFC-OTHER",
];

fn priority(class: &str) -> usize {
    match class {
        "IFCWALL" | "IFCWALLSTANDARDCASE" | "IFCWALLELEMENTEDCASE" | "IFCCURTAINWALL" => 0,
        "IFCCOLUMN" | "IFCCOLUMNSTANDARDCASE" => 1,
        "IFCSLAB" | "IFCSLABSTANDARDCASE" | "IFCSLABELEMENTEDCASE" => 2,
        "IFCDOOR" | "IFCDOORSTANDARDCASE" => 3,
        "IFCWINDOW" | "IFCWINDOWSTANDARDCASE" => 4,
        "IFCSTAIR" | "IFCSTAIRFLIGHT" => 5,
        "IFCFURNISHINGELEMENT" | "IFCFURNITURE" | "IFCSYSTEMFURNITUREELEMENT" => 6,
        "IFCSITE" | "IFCGEOGRAPHICELEMENT" => 8,
        _ => 7,
    }
}

impl LayerMode {
    pub fn name<'a>(self, common: &EntityCommon, role: &'a str, current: &'a str) -> &'a str {
        match self {
            Self::Standard => role,
            Self::Current => current,
            Self::Object => {
                // Pick one deterministic presentation for coincident contributors.
                // Never duplicate a stroke or modify the IFC source records.
                let rank = super::source::read(common)
                    .and_then(|s| s.elements.iter().map(|e| priority(e.ifc_type)).min())
                    .unwrap_or(7);
                OBJECT_LAYERS[match rank {
                    7 => 8,
                    8 => 7,
                    n => n,
                }]
            }
        }
    }

    pub fn apply(
        self,
        doc: &mut Document,
        entities: &mut [EntityType],
        current: &str,
    ) -> Result<(), String> {
        let ensure = |doc: &mut Document, name: &str, weight| -> Result<(), String> {
            if !doc.layers.contains(name) {
                let mut layer = document::tables::Layer::new(name);
                layer.handle = doc.allocate_handle();
                layer.line_weight = LineWeight::from_value(weight);
                doc.layers.add(layer).map_err(|e| e.to_string())?;
            }
            Ok(())
        };
        if self == Self::Standard {
            for (name, weight) in super::LAYERS {
                ensure(doc, name, weight)?;
            }
        } else {
            for entity in entities {
                let c = entity.common_mut();
                let name = self.name(c, &c.layer, current);
                ensure(doc, name, 13)?;
                if self == Self::Object {
                    c.line_weight =
                        LineWeight::from_value(if c.layer == super::CUT_LAYER { 35 } else { 13 });
                }
                c.layer = name.to_owned();
            }
        }
        Ok(())
    }
}
