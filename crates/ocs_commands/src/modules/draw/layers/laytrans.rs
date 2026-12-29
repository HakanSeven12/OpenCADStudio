// Layer translation — map this drawing's layers onto a set taken from another
// drawing, then move everything across.
//
// Drawings arrive from outside with someone else's layer names. Translating
// them is three separate jobs that the command, the dialog and the saved
// mappings all share: reading a target set out of another file, deciding which
// source layer becomes which target, and performing the move. Only the third
// touches the drawing, and it is the same move LAYMRG makes for a single pair,
// so both go through `merge_layer`. (#624)

use std::collections::BTreeMap;
use std::path::Path;

use document::tables::Layer;

use crate::scene::Scene;

/// A target layer read out of another drawing, with the properties the
/// translated layer should end up carrying.
#[derive(Clone, Debug)]
pub struct TargetLayer {
    pub name: String,
    pub layer: Layer,
}

/// One source layer and the target it becomes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mapping {
    pub from: String,
    pub to: String,
}

impl Mapping {
    /// Read one `from=to` (or `from->to`) argument. A mapping file uses the
    /// same two spellings, so what a command line accepts can also be written
    /// to a file and read back unchanged.
    pub fn parse(token: &str) -> Option<Mapping> {
        let (from, to) = token.split_once('=').or_else(|| token.split_once("->"))?;
        let (from, to) = (from.trim(), to.trim());
        (!from.is_empty() && !to.is_empty()).then(|| Mapping {
            from: from.to_string(),
            to: to.to_string(),
        })
    }
}

/// Write a mapping list as plain `from -> to` lines.
///
/// A drawing standards file is where the reference application keeps these,
/// but writing them there would mean inventing a place inside the drawing for
/// something no other application reads back. A small text file beside the
/// drawing carries the same information without touching the drawing's own
/// structure.
pub fn save_mappings(path: &Path, mappings: &[Mapping]) -> Result<(), String> {
    let body: String = mappings
        .iter()
        .map(|mapping| format!("{} -> {}\n", mapping.from, mapping.to))
        .collect();
    std::fs::write(path, body).map_err(|error| error.to_string())
}

/// Read a mapping list written by [`save_mappings`]. Blank and unparsable
/// lines are ignored, so a hand-edited file with a comment still loads.
pub fn load_mappings(path: &Path) -> Result<Vec<Mapping>, String> {
    let text = std::fs::read_to_string(path).map_err(|error| error.to_string())?;
    Ok(text
        .lines()
        .filter_map(|line| Mapping::parse(line.trim()))
        .collect())
}

/// What a translation should do beyond moving the objects.
#[derive(Clone, Copy, Debug, Default)]
pub struct Options {
    /// Reset each moved object's own colour and linetype to ByLayer, so the
    /// target layer's properties are what actually shows. Objects that override
    /// their layer would otherwise survive the translation looking unchanged.
    pub force_bylayer: bool,
}

/// What a translation did, for the command line and the log.
#[derive(Clone, Debug, Default)]
pub struct Report {
    /// Source layer, target layer, objects moved.
    pub translated: Vec<(String, String, usize)>,
    /// Mappings that could not run, with the reason.
    pub skipped: Vec<(String, String)>,
}

impl Report {
    pub fn objects(&self) -> usize {
        self.translated.iter().map(|(_, _, n)| n).sum()
    }

    /// Layer translation log stored beside the drawing.
    pub fn to_log(&self) -> String {
        let mut out = String::new();
        for (from, to, moved) in &self.translated {
            out.push_str(&crate::tf!("{from} -> {to}  ({moved} object(s))\n").into_owned());
        }
        for (layer, reason) in &self.skipped {
            out.push_str(&crate::tf!("{layer}: skipped — {reason}\n").into_owned());
        }
        out
    }
}

/// The layers another drawing defines, as translation targets.
///
/// Any drawing serves: a standards file, a template, or an already-correct
/// drawing. They are all the same format, so nothing here cares which.
pub fn load_targets(path: &Path) -> Result<Vec<TargetLayer>, String> {
    let document = crate::io::load_file(path)?;
    targets_from_document(&document)
}

/// Extract the translation targets from an already-parsed drawing — the
/// tail of [`load_targets`], reused by the web flow, which parses the
/// picked file's bytes before it gets here.
pub fn targets_from_document(document: &document::Document) -> Result<Vec<TargetLayer>, String> {
    let mut targets: Vec<TargetLayer> = document
        .layers
        .iter()
        // A layer the source drawing itself borrowed from a reference is not
        // part of the standard it is offering.
        .filter(|layer| !layer.name.contains('|') && !layer.flags.xref_dependent)
        .map(|layer| TargetLayer {
            name: layer.name.clone(),
            layer: layer.clone(),
        })
        .collect();
    targets.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    if targets.is_empty() {
        return Err(crate::t!("no layers found in that file").into_owned());
    }
    Ok(targets)
}

/// Layers of `scene` that a translation could move, current layer excluded —
/// the drawing has to keep drawing somewhere.
pub fn source_layers(scene: &Scene, current: &str) -> Vec<String> {
    let mut names: Vec<String> = scene
        .session.document
        .layers
        .names()
        .filter(|name| *name != "0" && !name.eq_ignore_ascii_case(current))
        .map(|name| name.to_string())
        .collect();
    names.sort_by_key(|name| name.to_lowercase());
    names
}

/// Pair up every source layer that a target names as well.
///
/// This is the mapping most translations want and all of them start from: the
/// two drawings already agree on those names, so the only thing to settle is
/// the properties.
pub fn map_same(sources: &[String], targets: &[TargetLayer]) -> Vec<Mapping> {
    let by_name: BTreeMap<String, &TargetLayer> = targets
        .iter()
        .map(|target| (target.name.to_lowercase(), target))
        .collect();
    sources
        .iter()
        .filter_map(|source| {
            by_name.get(&source.to_lowercase()).map(|target| Mapping {
                from: source.clone(),
                to: target.name.clone(),
            })
        })
        .collect()
}

/// Move everything on each mapped layer onto its target and drop the layer it
/// left. The target is created, with the properties the target drawing gave it,
/// when this drawing has no layer by that name.
pub fn translate(
    scene: &mut Scene,
    mappings: &[Mapping],
    targets: &[TargetLayer],
    current_layer: &str,
    options: Options,
) -> Report {
    let mut report = Report::default();
    for mapping in mappings {
        if mapping.from.eq_ignore_ascii_case(&mapping.to) {
            continue;
        }
        if mapping.from == "0" {
            report.skipped.push((
                mapping.from.clone(),
                crate::t!("layer \"0\" cannot be translated").into_owned(),
            ));
            continue;
        }
        if mapping.from.eq_ignore_ascii_case(current_layer) {
            report.skipped.push((
                mapping.from.clone(),
                crate::t!("it is the current layer").into_owned(),
            ));
            continue;
        }
        if !scene.session.document.layers.contains(&mapping.from) {
            report.skipped.push((
                mapping.from.clone(),
                crate::t!("no such layer in this drawing").into_owned(),
            ));
            continue;
        }
        // Bring the target in with the standard's own properties. An existing
        // layer of that name is left as it is: the drawing already has an
        // opinion about it, and silently restyling it would reach past what the
        // translation was asked to do.
        if !scene.session.document.layers.contains(&mapping.to) {
            let Some(target) = targets
                .iter()
                .find(|target| target.name.eq_ignore_ascii_case(&mapping.to))
            else {
                report.skipped.push((
                    mapping.from.clone(),
                    crate::t!("target layer is not in the loaded set").into_owned(),
                ));
                continue;
            };
            let mut layer = target.layer.clone();
            layer.name = target.name.clone();
            layer.handle = scene.session.document.allocate_handle();
            // Whatever reference the target drawing held it through does not
            // come with it.
            layer.flags.xref_dependent = false;
            layer.xref_block_record_handle = document::Handle::NULL;
            let _ = scene.session.document.layers.add(layer);
        }
        let moved = merge_layer(scene, &mapping.from, &mapping.to, options.force_bylayer);
        report
            .translated
            .push((mapping.from.clone(), mapping.to.clone(), moved));
    }
    if !report.translated.is_empty() {
        let touched: Vec<String> = report
            .translated
            .iter()
            .map(|(_, to, _)| to.clone())
            .collect();
        scene.invalidate_dependency_index();
        scene.invalidate_layer_dependencies(&touched);
    }
    report
}

/// Move every object off `from` onto `to` and drop `from`. Returns how many
/// objects moved.
///
/// The entity list is flat and holds block definitions too, so objects inside
/// blocks travel with the rest rather than being left behind on a layer that no
/// longer exists. Attributes are not in that list: they live inside their
/// insert and carry a layer of their own, so they are walked separately.
pub fn merge_layer(scene: &mut Scene, from: &str, to: &str, force_bylayer: bool) -> usize {
    let mut moved = 0usize;
    for entity in scene.session.document.entities_mut() {
        if let document::EntityType::Insert(insert) = entity {
            for attribute in &mut insert.attributes {
                if attribute.common.layer == from {
                    move_common(&mut attribute.common, to, force_bylayer);
                    moved += 1;
                }
            }
        }
        if entity.common().layer != from {
            continue;
        }
        move_common(entity.common_mut(), to, force_bylayer);
        moved += 1;
    }
    scene.session.document.layers.remove(from);
    moved
}

fn move_common(common: &mut document::entities::EntityCommon, to: &str, force_bylayer: bool) {
    common.layer = to.to_string();
    if force_bylayer {
        common.color = document::Color::ByLayer;
        common.color_name = None;
        common.color_book_handle = None;
        common.linetype = String::new();
        common.linetype_handle = None;
        common.line_weight = document::LineWeight::ByLayer;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use document::entities::{AttributeEntity, EntityType, Insert};
    use document::Vector3;

    #[test]
    fn merge_layer_moves_attributes_inside_inserts() {
        let mut scene = Scene::new();
        let mut attribute = AttributeEntity::new("TAG".into(), "value".into());
        attribute.common.layer = "A".into();
        attribute.common.color = document::Color::from_index(1);
        let mut insert = Insert::new("BLK", Vector3::ZERO);
        insert.attributes.push(attribute);
        let handle = scene.add_entity(EntityType::Insert(Box::new(insert)));

        let moved = merge_layer(&mut scene, "A", "B", true);

        let Some(EntityType::Insert(insert)) = scene.session.document.get_entity(handle) else {
            panic!("insert missing");
        };
        assert_eq!(moved, 1);
        assert_eq!(insert.common.layer, "0");
        assert_eq!(insert.attributes[0].common.layer, "B");
        assert_eq!(insert.attributes[0].common.color, document::Color::ByLayer);
    }
}
