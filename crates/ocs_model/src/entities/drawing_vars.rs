//! System variables kept in the drawing's variable dictionary
//! (`DICTIONARYVAR` records), read and written by name.

use document::objects::ObjectType;
use document::{Document, Handle};

/// A system variable stored in the drawing's variable dictionary.
pub fn drawing_variable(doc: &Document, name: &str) -> Option<String> {
    doc.drawing_variable(name).map(str::to_string)
}

/// Write a drawing variable, creating the variable dictionary and record when
/// needed so new drawings preserve the value too.
pub fn set_drawing_variable(doc: &mut Document, name: &str, value: &str) {
    // The codec follows the header's root pointer; repair a stale one first.
    crate::entities::annotative::root_named_dict_handle(doc);
    doc.set_drawing_variable(name, value);
}

/// The layout tab that was active when the drawing was saved — the `CTAB`
/// system variable (stored in the variable dictionary as a `DICTIONARYVAR`).
/// A drawing saved in paper space without one was left on the layout that the
/// `*Paper_Space` block draws: that name always goes to the paper layout used
/// last. `None` when the file recorded no current tab.
pub fn saved_active_layout(doc: &Document) -> Option<String> {
    drawing_variable(doc, "CTAB")
        .filter(|s| !s.is_empty())
        .or_else(|| last_paper_layout(doc).filter(|_| !doc.header.show_model_space))
}

/// The block of the paper layout used last.
const PAPER_SPACE: &str = "*Paper_Space";

/// The layout whose block is `*Paper_Space`.
fn last_paper_layout(doc: &Document) -> Option<String> {
    let block = doc.block_records.get(PAPER_SPACE)?.handle;
    doc.objects.values().find_map(|object| match object {
        ObjectType::Layout(layout) if layout.block_record == block => Some(layout.name.clone()),
        _ => None,
    })
}

/// Puts `CTAB` right in a drawing just read. Another program can leave the one
/// saved here as it was and still say which space it had open: by TILEMODE,
/// and by the paper space block of the header, which has the name
/// `*Paper_Space` and the limits of its sheet (#6048).
pub fn trust_the_open_space(doc: &mut Document) {
    let Some(told) = drawing_variable(doc, "CTAB").filter(|name| !name.is_empty()) else {
        return;
    };
    let open = if doc.header.show_model_space {
        // A DXF without a TILEMODE reads as one in model space.
        if doc.dwg_source_version.is_none() {
            return;
        }
        "Model".to_string()
    } else {
        let named = doc.block_records.get(PAPER_SPACE).map(|record| record.handle);
        if named != Some(doc.header.paper_space_block_handle) {
            return;
        }
        let Some(open) = last_paper_layout(doc) else {
            return;
        };
        // A drawing of an old version of this program can name another sheet's
        // block there; its header has the limits of the one that was open.
        if limits_are_of(doc, &told) && !limits_are_of(doc, &open) {
            return;
        }
        open
    };
    if !told.eq_ignore_ascii_case(&open) {
        set_saved_active_layout(doc, &open);
    }
}

/// Whether the header has the paper limits of the layout `name`.
fn limits_are_of(doc: &Document, name: &str) -> bool {
    let (min, max) = (doc.header.paper_space_limits_min, doc.header.paper_space_limits_max);
    let same = |(x, y): (f64, f64), at: document::types::Vector2| {
        (x - at.x).abs().max((y - at.y).abs()) <= 1e-6
    };
    doc.objects.values().any(|object| {
        matches!(object, ObjectType::Layout(layout) if layout.name.eq_ignore_ascii_case(name)
            && same(layout.min_limits, min) && same(layout.max_limits, max))
    })
}

/// Record `name` as the active layout tab (`CTAB`) so the next save round-trips
/// which space was open. Updates the existing `CTAB` variable in place, or
/// creates one under the root named-object dictionary when the drawing never
/// carried it (e.g. a document authored here from scratch) — otherwise the exact
/// paper layout would be lost and reopening fell back to the first paper tab.
pub fn set_saved_active_layout(doc: &mut Document, name: &str) {
    set_drawing_variable(doc, "CTAB", name);
}

/// Give the block `*Paper_Space` to the paper layout used last: the open one,
/// or in the Model tab the one the header names. Other programs open a drawing
/// left in paper space there, whatever `CTAB` says, and a format with a single
/// paper space keeps that layout. Two blocks trade names; every layout keeps
/// its own block.
///
/// Without a paper space the drawing does not open in other programs, so one
/// whose paper layouts are all gone gets an empty one.
pub fn give_paper_space_to_last_layout(doc: &mut Document) {
    if last_used_paper_block(doc).is_none() && !doc.block_records.contains(PAPER_SPACE) {
        let _ = doc.add_layout("Layout1");
    }
    let Some(block) = last_used_paper_block(doc) else {
        return;
    };
    doc.header.paper_space_block_handle = block;
    let record = doc.block_records.iter().find(|record| record.handle == block);
    let Some(name) = record.map(|record| record.name.clone()) else {
        return;
    };
    if name.eq_ignore_ascii_case(PAPER_SPACE) {
        return;
    }
    // Through a name that no block can have. Without a `*Paper_Space`, whose
    // layout was deleted, only the second step finds its block.
    const ASIDE: &str = "*Paper_Space?";
    for (from, to) in [(PAPER_SPACE, ASIDE), (&name, PAPER_SPACE), (ASIDE, &name)] {
        let _ = doc.block_records.rename(from, to);
    }
}

fn last_used_paper_block(doc: &Document) -> Option<Handle> {
    let sheets = || {
        doc.objects.values().filter_map(|object| match object {
            ObjectType::Layout(layout)
                if !layout.block_record.is_null() && !layout.name.eq_ignore_ascii_case("Model") =>
            {
                Some(layout)
            }
            _ => None,
        })
    };
    let open = saved_active_layout(doc).filter(|_| !doc.header.show_model_space);
    let last = doc.header.paper_space_block_handle;
    open.and_then(|name| sheets().find(|sheet| sheet.name.eq_ignore_ascii_case(&name)))
        .or_else(|| sheets().find(|sheet| sheet.block_record == last))
        .or_else(|| sheets().min_by_key(|sheet| (sheet.tab_order, sheet.handle)))
        .map(|sheet| sheet.block_record)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The layout whose block is `*Paper_Space` is the paper layout used last,
    /// which a drawing saved in paper space without a CTAB was left on.
    #[test]
    fn a_drawing_without_ctab_was_left_on_the_sheet_paper_space_draws() {
        let mut doc = Document::new();
        doc.add_layout("Second").unwrap();
        doc.header.show_model_space = false;
        assert_eq!(saved_active_layout(&doc).as_deref(), Some("Layout1"));

        let sheet = |doc: &Document, name: &str| {
            doc.objects.values().find_map(|object| match object {
                ObjectType::Layout(layout) if layout.name == name => Some(layout.block_record),
                _ => None,
            })
        };
        let (first, second) = (sheet(&doc, "Layout1").unwrap(), sheet(&doc, "Second").unwrap());
        for object in doc.objects.values_mut() {
            if let ObjectType::Layout(layout) = object {
                layout.block_record = match layout.block_record {
                    block if block == first => second,
                    block if block == second => first,
                    block => block,
                };
            }
        }
        assert_eq!(saved_active_layout(&doc).as_deref(), Some("Second"));

        doc.header.show_model_space = true;
        assert_eq!(saved_active_layout(&doc), None, "saved in the Model tab");
        doc.header.show_model_space = false;
        set_saved_active_layout(&mut doc, "Layout1");
        assert_eq!(saved_active_layout(&doc).as_deref(), Some("Layout1"), "CTAB says so");
    }

    /// Another program left the drawing on another sheet and `CTAB` as it was
    /// saved here (#6048).
    #[test]
    fn the_sheet_another_program_left_open_counts_over_an_old_ctab() {
        let mut doc = Document::new();
        doc.add_layout("Second").unwrap();
        let mut blocks = std::collections::HashMap::new();
        for object in doc.objects.values_mut() {
            if let ObjectType::Layout(layout) = object {
                layout.max_limits = if layout.name == "Second" { (420.0, 594.0) } else { (420.0, 297.0) };
                blocks.insert(layout.name.clone(), layout.block_record);
            }
        }
        // As this program saves it with Layout1 open.
        let leave_on = |doc: &mut Document, name: &str, height: f64| {
            doc.header.show_model_space = false;
            doc.header.paper_space_block_handle = blocks[name];
            doc.header.paper_space_limits_min = document::types::Vector2::new(0.0, 0.0);
            doc.header.paper_space_limits_max = document::types::Vector2::new(420.0, height);
        };
        leave_on(&mut doc, "Layout1", 297.0);
        set_saved_active_layout(&mut doc, "Layout1");
        give_paper_space_to_last_layout(&mut doc);
        trust_the_open_space(&mut doc);
        assert_eq!(saved_active_layout(&doc).as_deref(), Some("Layout1"));

        // The other program goes to Second: the header, its limits and the
        // name of the block, but not CTAB.
        leave_on(&mut doc, "Second", 594.0);
        for (from, to) in [("*Paper_Space", "*Aside"), ("*Paper_Space0", "*Paper_Space"), ("*Aside", "*Paper_Space0")] {
            let _ = doc.block_records.rename(from, to);
        }
        let named = doc.block_records.get("*Paper_Space").map(|record| record.handle);
        assert_eq!(named, Some(blocks["Second"]));
        trust_the_open_space(&mut doc);
        assert_eq!(saved_active_layout(&doc).as_deref(), Some("Second"));

        // Then to the Model tab. Only a DWG always says so.
        doc.header.show_model_space = true;
        trust_the_open_space(&mut doc);
        assert_eq!(saved_active_layout(&doc).as_deref(), Some("Second"));
        doc.dwg_source_version = Some(document::DxfVersion::AC1032);
        trust_the_open_space(&mut doc);
        assert_eq!(saved_active_layout(&doc).as_deref(), Some("Model"));

        // An old version of this program named the block of the first sheet
        // whatever was open; the limits are those of the open one.
        leave_on(&mut doc, "Second", 297.0);
        set_saved_active_layout(&mut doc, "Layout1");
        trust_the_open_space(&mut doc);
        assert_eq!(saved_active_layout(&doc).as_deref(), Some("Layout1"));
    }
}
