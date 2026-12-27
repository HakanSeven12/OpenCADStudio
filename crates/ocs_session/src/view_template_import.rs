//! View templates of another drawing, with the linetypes and the scales they
//! name, to bring into this one.

use document::objects::ObjectType;
use document::tables::{LineType, TextStyle};
use document::{Document, Handle};

use crate::clipboard::{kernel::merge_table_records, ClipboardDeps};
use crate::scale_list::scale_unit_factor;
use crate::view_templates::{templates, ViewTemplate};

/// A scale of the other drawing.
#[derive(Debug, Clone, PartialEq)]
pub struct ImportedScale {
    pub name: String,
    pub paper: f64,
    /// In the unit of the paper, so it means the same in a drawing with
    /// another unit.
    pub drawing: f64,
}

/// What a drawing offers. The rules name linetypes by the handles they have
/// there; [`Import::linetype_name`] says which.
#[derive(Debug, Clone, Default)]
pub struct Import {
    pub templates: Vec<ViewTemplate>,
    linetypes: Vec<LineType>,
    /// The styles that shapes and texts in the linetypes point to.
    styles: Vec<TextStyle>,
    scales: Vec<ImportedScale>,
}

/// `name` without the xref that it came from, which does not come along.
fn own_name(name: &str) -> String {
    name.rsplit('|').next().unwrap_or(name).to_string()
}

impl Import {
    pub fn read(doc: &Document) -> Self {
        let templates = templates(doc);
        let rules = templates.iter().flat_map(|template| &template.rules);
        let used: Vec<Handle> = rules.filter_map(|rule| rule.settings.linetype).collect();
        let linetypes: Vec<LineType> = doc
            .line_types
            .iter()
            .filter(|linetype| used.contains(&linetype.handle))
            .cloned()
            .map(|mut linetype| {
                linetype.name = own_name(&linetype.name);
                linetype.xref_dependent = false;
                linetype.xref_block_record_handle = Handle::NULL;
                linetype
            })
            .collect();
        let segments = linetypes.iter().flat_map(|linetype| &linetype.elements);
        let pointed: Vec<Handle> = segments
            .filter_map(|element| Some(element.complex.as_ref()?.style_handle))
            .collect();
        let styles = doc
            .text_styles
            .iter()
            .filter(|style| pointed.contains(&style.handle))
            .cloned()
            .map(|mut style| {
                style.name = own_name(&style.name);
                style.xref_dependent = false;
                style.xref_block_record_handle = Handle::NULL;
                style
            })
            .collect();
        let unit = scale_unit_factor(doc);
        let scales = doc
            .objects
            .values()
            .filter_map(|object| match object {
                ObjectType::Scale(scale) if !scale.is_temporary => Some(scale),
                _ => None,
            })
            .filter(|scale| {
                templates.iter().any(|template| {
                    let name = template.scale.as_deref();
                    name.is_some_and(|name| name.eq_ignore_ascii_case(&scale.name))
                })
            })
            .map(|scale| ImportedScale {
                name: scale.name.clone(),
                paper: scale.paper_units,
                drawing: scale.drawing_units * unit,
            })
            .collect();
        Self {
            templates,
            linetypes,
            styles,
            scales,
        }
    }

    /// The name of the linetype that has `handle` in the other drawing.
    pub fn linetype_name(&self, handle: Handle) -> Option<&str> {
        let mut linetypes = self.linetypes.iter();
        let found = linetypes.find(|linetype| linetype.handle == handle)?;
        Some(&found.name)
    }

    pub fn scale(&self, name: &str) -> Option<&ImportedScale> {
        let mut scales = self.scales.iter();
        scales.find(|scale| scale.name.eq_ignore_ascii_case(name))
    }

    /// The linetype `name` in `doc`. One that `doc` lacks is made there; its
    /// own one of that name stays as it is, as with a paste.
    pub fn bring_linetype(&self, doc: &mut Document, name: &str) -> Option<Handle> {
        if !doc.line_types.contains(name) {
            let same = |linetype: &&LineType| linetype.name.eq_ignore_ascii_case(name);
            let deps = ClipboardDeps {
                linetypes: self
                    .linetypes
                    .iter()
                    .filter(same)
                    .take(1)
                    .cloned()
                    .collect(),
                linetype_styles: self.styles.clone(),
                ..Default::default()
            };
            merge_table_records(doc, &deps);
        }
        doc.line_types.get(name).map(|linetype| linetype.handle)
    }
}

#[cfg(test)]
mod tests;
