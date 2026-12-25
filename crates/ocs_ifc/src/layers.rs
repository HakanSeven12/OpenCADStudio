//! CAD presentation only. The comparison snapshot keeps the original drawing role.
use std::collections::BTreeSet;

use document::{
    entities::EntityCommon,
    types::{Color, LineWeight},
    Document, EntityType,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LayerMode {
    #[default]
    Standard,
    /// XREFs created before the explicit cut/projection-only setting.
    LegacyStandard,
    Object,
    Current,
    /// Fixed buckets used by existing layers/object-1 XREFs only.
    LegacyObject,
}

const LEGACY_LAYERS: [&str; 9] = [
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

// IFC classes are STEP identifiers, not arbitrary CAD layer names. Accept
// previously unseen classes, but never copy reserved characters from XDATA.
fn object_layer(class: &str) -> Option<String> {
    if !(4..=253).contains(&class.len()) {
        return None;
    }
    let class = class.to_ascii_uppercase();
    let kind = class.strip_prefix("IFC")?;
    let base = kind
        .strip_suffix("STANDARDCASE")
        .or_else(|| kind.strip_suffix("ELEMENTEDCASE"))
        .unwrap_or(kind);
    if !base.as_bytes().first()?.is_ascii_alphabetic()
        || !base.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
    {
        return None;
    }
    Some(format!("IFC-{base}"))
}

pub(super) fn model_layers<'a>(classes: impl Iterator<Item = &'a str>) -> Vec<String> {
    classes
        .collect::<BTreeSet<_>>()
        .into_iter()
        .map(|class| object_layer(class).unwrap_or_else(|| "IFC-OTHER".into()))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

// Keep the existing discipline order on shared spans. Break ties by
// normalized layer name, independently of STEP order and contributor IDs.
fn stroke_layer<'a>(classes: impl Iterator<Item = &'a str>) -> String {
    classes
        .filter_map(|class| Some((priority(class), object_layer(class)?)))
        .min()
        .map(|(_, layer)| layer)
        .unwrap_or_else(|| "IFC-OTHER".into())
}

impl LayerMode {
    pub fn name(self, common: &EntityCommon, role: &str, current: &str) -> String {
        match self {
            Self::Standard | Self::LegacyStandard => role.to_owned(),
            Self::Current => current.to_owned(),
            Self::Object => stroke_layer(
                super::source::read(common)
                    .into_iter()
                    .flat_map(|s| s.elements)
                    .map(|e| e.ifc_type),
            ),
            Self::LegacyObject => {
                // Pick one deterministic presentation for coincident contributors.
                // Never duplicate a stroke or modify the IFC source records.
                let rank = super::source::read(common)
                    .and_then(|s| s.elements.iter().map(|e| priority(e.ifc_type)).min())
                    .unwrap_or(7);
                LEGACY_LAYERS[match rank {
                    7 => 8,
                    8 => 7,
                    n => n,
                }]
                .to_owned()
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
        let ensure_cut_hatch = |doc: &mut Document| -> Result<(), String> {
            if !doc.layers.contains(super::CUT_HATCH_LAYER) {
                let mut layer = document::tables::Layer::new(super::CUT_HATCH_LAYER);
                layer.handle = doc.allocate_handle();
                layer.line_weight = LineWeight::from_value(13);
                layer.color = Color::Index(8);
                doc.layers.add(layer).map_err(|e| e.to_string())?;
            }
            Ok(())
        };
        if matches!(self, Self::Standard | Self::LegacyStandard) {
            for (name, weight) in super::LAYERS {
                ensure(doc, name, weight)?;
            }
            if self == Self::LegacyStandard {
                ensure(doc, super::TERRAIN_LAYER, 13)?;
            }
            if entities
                .iter()
                .any(|e| e.common().layer == super::CUT_HATCH_LAYER)
            {
                ensure_cut_hatch(doc)?;
            }
        } else {
            for entity in entities {
                let is_cut_hatch = matches!(entity, EntityType::Hatch(_))
                    && entity.common().layer == super::CUT_HATCH_LAYER;
                if is_cut_hatch && matches!(self, Self::Object | Self::LegacyObject) {
                    ensure_cut_hatch(doc)?;
                    continue;
                }
                let c = entity.common_mut();
                let name = self.name(c, &c.layer, current);
                ensure(doc, &name, 13)?;
                if is_cut_hatch && self == Self::Current && c.color == Color::ByLayer {
                    c.color = Color::Index(8);
                }
                if matches!(self, Self::Object | Self::LegacyObject) {
                    c.line_weight =
                        LineWeight::from_value(if c.layer == super::CUT_LAYER { 35 } else { 13 });
                }
                c.layer = name;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ifc_layers_merge_only_representation_variants() {
        let classes = [
            "IFCWALLSTANDARDCASE",
            "IfcWall",
            "IFCWALLELEMENTEDCASE",
            "IFCCURTAINWALL",
            "IFCBEAMSTANDARDCASE",
            "IFCSTAIR",
            "IFCSTAIRFLIGHT",
            "IFCMEMBER",
            "IFCPLATE",
            "IFCSITE",
            "IFCFURNISHINGELEMENT",
            "IFCFURNITURE",
            "IFCPIPESEGMENT",
        ];
        assert_eq!(
            model_layers(classes.into_iter()),
            [
                "IFC-BEAM",
                "IFC-CURTAINWALL",
                "IFC-FURNISHINGELEMENT",
                "IFC-FURNITURE",
                "IFC-MEMBER",
                "IFC-PIPESEGMENT",
                "IFC-PLATE",
                "IFC-SITE",
                "IFC-STAIR",
                "IFC-STAIRFLIGHT",
                "IFC-WALL",
            ]
        );
    }

    #[test]
    fn ifc_shared_strokes_are_stable_and_reject_invalid_layer_names() {
        let classes = ["IFCPLATE", "IFCMEMBER", "IFCSITE", "IFC|BAD"];
        assert_eq!(stroke_layer(classes.into_iter()), "IFC-MEMBER");
        assert_eq!(stroke_layer(classes.into_iter().rev()), "IFC-MEMBER");
        assert_eq!(
            stroke_layer(["IFCWALLSTANDARDCASE", "IFCPLATE"].into_iter()),
            "IFC-WALL"
        );
        assert_eq!(
            stroke_layer(["IFC", "IFC/BAD", ""].into_iter()),
            "IFC-OTHER"
        );
        assert_eq!(stroke_layer(std::iter::empty()), "IFC-OTHER");
    }
}
