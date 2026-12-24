//! System variables kept in the drawing's variable dictionary
//! (`DICTIONARYVAR` records), read and written by name.

use document::objects::ObjectType;
use document::Document;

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

/// The layout whose block is `*Paper_Space`.
fn last_paper_layout(doc: &Document) -> Option<String> {
    let block = doc.block_records.get("*Paper_Space")?.handle;
    doc.objects.values().find_map(|object| match object {
        ObjectType::Layout(layout) if layout.block_record == block => Some(layout.name.clone()),
        _ => None,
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
}
