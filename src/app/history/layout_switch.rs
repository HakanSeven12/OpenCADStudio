//! What going to another layout writes into the drawing.
//!
//! Going to a layout is no edit: a click on its tab is no undo step. Inside a
//! plugin's undo group the same switch still writes its traces: which space is
//! open, the open sheet's settings in the header, and the views left behind.
//! A group that did nothing else leaves no step (#5964).

use document::objects::ObjectType;
use document::tables::VPort;
use document::types::{Vector2, Vector3};
use document::{Document, EntityType, Handle};

/// Gives `before` the traces a switch left in `after`, which has the layout
/// `current` open. What still differs then is an edit.
pub(super) fn take_over(before: &mut Document, after: &Document, current: &str) {
    take_over_header(before, after, current);
    take_over_text_style(before, after);
    take_over_open_layout(before, after);
    let is_model_view = |view: &&VPort| view.name.eq_ignore_ascii_case("*Active");
    let named = |document: &Document| -> Vec<VPort> {
        document.vports.iter().filter(|view| !is_model_view(view)).cloned().collect()
    };
    if before.vports.handle() == after.vports.handle() && named(before) == named(after) {
        before.vports = after.vports.clone();
    }
    for (handle, object) in before.objects.iter_mut() {
        if let (ObjectType::Layout(old), Some(ObjectType::Layout(new))) =
            (object, after.objects.get(handle))
        {
            old.min_extents = new.min_extents;
            old.max_extents = new.max_extents;
        }
    }
}

/// The header holds the settings of the sheet opened last. A setting that
/// differs from what the open sheet stores was edited there.
fn take_over_header(before: &mut Document, after: &Document, current: &str) {
    let (old, new) = (&mut before.header, &after.header);
    old.show_model_space = new.show_model_space;
    old.paper_space_block_handle = new.paper_space_block_handle;
    old.paper_space_extents_min = new.paper_space_extents_min;
    old.paper_space_extents_max = new.paper_space_extents_max;
    let sheet = after.objects.values().find_map(|object| match object {
        ObjectType::Layout(layout) if layout.name == current && current != "Model" => Some(layout),
        _ => None,
    });
    let Some(sheet) = sheet else {
        old.paper_space_linetype_scaling = new.paper_space_linetype_scaling;
        old.paper_space_limit_check = new.paper_space_limit_check;
        old.paper_space_insertion_base = new.paper_space_insertion_base;
        old.paper_space_limits_min = new.paper_space_limits_min;
        old.paper_space_limits_max = new.paper_space_limits_max;
        return;
    };
    let (base, min, max) = (sheet.insertion_base, sheet.min_limits, sheet.max_limits);
    old.paper_space_linetype_scaling = sheet.flags & 1 != 0;
    old.paper_space_limit_check = sheet.flags & 2 != 0;
    old.paper_space_insertion_base = Vector3::new(base.0, base.1, base.2);
    old.paper_space_limits_min = Vector2::new(min.0, min.1);
    old.paper_space_limits_max = Vector2::new(max.0, max.1);
}

/// The header of a new drawing names the text style of its dimensions; going to
/// another drawing adds that style's handle. The style is still the same.
fn take_over_text_style(before: &mut Document, after: &Document) {
    let (old, new) = (&mut before.header, &after.header);
    let same = |name: &str| name.eq_ignore_ascii_case(&old.dim_text_style_name);
    if old.dim_text_style_handle.is_null()
        && same(&new.dim_text_style_name)
        && after
            .text_styles
            .iter()
            .any(|style| style.handle == new.dim_text_style_handle && same(&style.name))
    {
        old.dim_text_style_handle = new.dim_text_style_handle;
        old.dim_text_style_name.clone_from(&new.dim_text_style_name);
    }
}

/// `CTAB`, the drawing variable that names the open layout. The first switch
/// adds it, and the dictionary of the variables with it when there is none.
fn take_over_open_layout(before: &mut Document, after: &Document) {
    const VARIABLES: &str = "AcDbVariableDictionary";
    const OPEN: &str = "CTAB";
    let dictionary = |document: &Document, handle: Handle, key: &str| match document.objects.get(&handle) {
        Some(ObjectType::Dictionary(dictionary)) => dictionary.get(key),
        _ => None,
    };
    let root = after.header.named_objects_dict_handle;
    let Some(variables) = dictionary(after, root, VARIABLES) else { return };
    let Some(open) = dictionary(after, variables, OPEN) else { return };
    let Some(value) = after.objects.get(&open) else { return };
    before.objects.insert(open, value.clone());
    for (parent, key, child) in [(root, VARIABLES, variables), (variables, OPEN, open)] {
        if parent == variables && !before.objects.contains_key(&variables) {
            let mut made = match after.objects.get(&variables) {
                Some(ObjectType::Dictionary(made)) => made.clone(),
                _ => return,
            };
            made.entries.clear();
            before.objects.insert(variables, ObjectType::Dictionary(made));
        }
        if let Some(ObjectType::Dictionary(dictionary)) = before.objects.get_mut(&parent) {
            if dictionary.get(key).is_none() {
                dictionary.add_entry(key, child);
            }
        }
    }
}

/// Whether two images of a sheet's own viewport differ in its view alone,
/// which leaving the sheet stores there.
pub(super) fn same_but_for_view(before: &EntityType, after: &EntityType) -> bool {
    let (EntityType::Viewport(old), EntityType::Viewport(new)) = (before, after) else {
        return false;
    };
    let mut old = old.clone();
    old.view_center = new.view_center;
    old.view_target = new.view_target;
    old.view_direction = new.view_direction;
    old.view_height = new.view_height;
    old.twist_angle = new.twist_angle;
    old.status.perspective = new.status.perspective;
    old.lens_length = new.lens_length;
    old.common.raw_record = new.common.raw_record.clone();
    old == *new
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::creation_style as styles;

    /// Going to another drawing and back gives the header the handle of the
    /// text style it only named; another style is an edit (#6033).
    #[test]
    fn the_named_text_style_getting_its_handle_is_no_edit() {
        let mut before = Document::new();
        styles::ensure_metric_text_styles(&mut before);
        before.header.current_dimstyle_handle = styles::ensure_iso_dim_style(&mut before);
        before.header.current_dimstyle_name = "ISO-25".into();
        styles::stamp_header_dim_overrides(&mut before, None);
        before.header.dim_text_style_handle = Handle::NULL;

        let mut after = before.clone();
        let overrides = styles::header_dim_overrides(&after);
        styles::stamp_header_dim_overrides(&mut after, overrides.as_ref());
        assert!(!after.header.dim_text_style_handle.is_null() && before != after);
        let mut same = before.clone();
        take_over(&mut same, &after, "Model");
        assert!(same == after);

        let other = after.text_styles.iter().find(|style| {
            !style.name.eq_ignore_ascii_case(&before.header.dim_text_style_name)
        });
        let (name, handle) = other.map(|style| (style.name.clone(), style.handle)).expect("another style");
        after.header.dim_text_style_name = name;
        after.header.dim_text_style_handle = handle;
        take_over(&mut before, &after, "Model");
        assert!(before != after);
    }
}
