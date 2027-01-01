//! The Properties dialog of a sheet set, a subset or a sheet: its rows and
//! what they write.

use super::*;
use crate::ui::window::sheet_set::PropRow;

/// A row of the dialog.
fn row(group: &'static str, label: &'static str, key: RowKey, value: String) -> PropRow {
    PropRow {
        group,
        label,
        key,
        value,
    }
}

/// The component the rows are read from: `el` is `id` of `db`.
struct Source<'a> {
    db: &'a SheetSetDatabase,
    id: &'a str,
    el: &'a ss::Element,
}

impl Source<'_> {
    fn prop(&self, name: &str) -> String {
        self.el.prop(name).unwrap_or("").to_string()
    }

    fn template(&self) -> String {
        self.db
            .layout_reference(self.id, "DefDwtLayout")
            .map(|t| format!("{} ({})", t.name, t.file_name))
            .unwrap_or_default()
    }

    fn prompt(&self) -> String {
        if self.el.prop("PromptForDwt").is_some_and(|v| v.trim() != "0") {
            "Yes"
        } else {
            "No"
        }
        .to_string()
    }

    fn named_file(&self, name: &str) -> String {
        self.el
            .named(name)
            .map(|r| self.db.resolve_file(r))
            .unwrap_or_default()
    }

    /// The rows of a sheet set; `set` as [`build_properties`] takes it.
    fn sheet_set_rows(&self, set: Option<usize>) -> Vec<PropRow> {
        let mut rows = vec![
            row("Sheet Set", "Name", RowKey::Prop("Name"), self.prop("Name")),
            row(
                "Sheet Set",
                "Sheet set data file",
                RowKey::ReadOnly,
                self.db.path.clone().unwrap_or_default(),
            ),
            row(
                "Sheet Set",
                "Description",
                RowKey::Prop("Desc"),
                self.prop("Desc"),
            ),
        ];
        let resources = self.el
            .named("Resources")
            .map(|r| {
                r.children
                    .iter()
                    .map(|c| self.db.resolve_file(c))
                    .collect::<Vec<_>>()
                    .join("; ")
            })
            .unwrap_or_default();
        rows.push(row("Sheet Set", "Model view", RowKey::ReadOnly, resources));
        let label_block = self.el
            .named("DefLabelBlk")
            .map(|r| format!("{} ({})", r.prop("Name").unwrap_or(""), self.db.resolve_file(r)))
            .unwrap_or_default();
        // The wizard's draft set has no index to read blocks through.
        let blocks_key = |key| if set.is_some() { key } else { RowKey::ReadOnly };
        rows.push(row(
            "Sheet Set",
            "Label block for views",
            blocks_key(RowKey::LabelBlock),
            label_block,
        ));
        let callouts = self.el
            .named("CalloutBlocks")
            .map(|r| {
                r.children
                    .iter()
                    .filter_map(|c| c.prop("Name"))
                    .collect::<Vec<_>>()
                    .join("; ")
            })
            .unwrap_or_default();
        rows.push(row(
            "Sheet Set",
            "Callout blocks",
            blocks_key(RowKey::Callouts),
            callouts,
        ));
        rows.push(row(
            "Sheet Set",
            "Page setup overrides file",
            RowKey::File("AltPageSetups"),
            self.named_file("AltPageSetups"),
        ));
        for (label, name) in [
            ("Project number", "ProjectNumber"),
            ("Project name", "ProjectName"),
            ("Project phase", "ProjectPhase"),
            ("Project milestone", "ProjectMilestone"),
        ] {
            rows.push(row(
                "Project Control",
                label,
                RowKey::Prop(name),
                self.prop(name),
            ));
        }
        rows.push(row(
            "Sheet Creation",
            "Sheet storage location",
            RowKey::Folder("NewSheetLocation"),
            self.named_file("NewSheetLocation"),
        ));
        rows.push(row(
            "Sheet Creation",
            "Sheet creation template",
            RowKey::Template,
            self.template(),
        ));
        rows.push(row(
            "Sheet Creation",
            "Prompt for template",
            RowKey::PromptTemplate,
            self.prompt(),
        ));
        rows
    }

    fn subset_rows(&self) -> Vec<PropRow> {
        let mut rows = vec![row(
            "Subset",
            "Subset name",
            RowKey::Prop("Name"),
            self.prop("Name"),
        )];
        let publish = if self.el
            .prop("OverrideSheetPublish")
            .is_some_and(|v| v.trim() == "-1")
        {
            "Do Not Publish Sheets"
        } else {
            "Publish by Sheet 'Include for Publish' Setting"
        };
        rows.push(row(
            "Subset",
            "Publish sheets in subset",
            RowKey::Publish,
            publish.to_string(),
        ));
        rows.push(row(
            "Subset",
            "New sheet location",
            RowKey::Folder("NewSheetLocation"),
            self.named_file("NewSheetLocation"),
        ));
        rows.push(row(
            "Subset",
            "Sheet creation template",
            RowKey::Template,
            self.template(),
        ));
        rows.push(row(
            "Subset",
            "Prompt for template",
            RowKey::PromptTemplate,
            self.prompt(),
        ));
        rows
    }

    fn sheet_rows(&self) -> Vec<PropRow> {
        let mut rows = Vec::new();
        for (label, name) in [
            ("Title", "Title"),
            ("Number", "Number"),
            ("Description", "Desc"),
            ("Revision number", "RevisionNumber"),
            ("Revision date", "RevisionDate"),
            ("Issue purpose", "IssuePurpose"),
            ("Category", "Category"),
        ] {
            rows.push(row("Sheet", label, RowKey::Prop(name), self.prop(name)));
        }
        let layout = self.db.layout_reference(self.id, "Layout").unwrap_or_default();
        rows.push(row("Sheet", "Layout name", RowKey::ReadOnly, layout.name));
        rows.push(row(
            "Sheet",
            "Drawing file",
            RowKey::ReadOnly,
            layout.file_name,
        ));
        rows
    }
}

/// The Properties rows for component `id` of `db` (`set` = its index among
/// the open sets; `None` for the wizard's draft).
pub(in crate::app) fn build_properties(
    db: &SheetSetDatabase,
    id: &str,
    set: Option<usize>,
) -> Properties {
    let el = db.find(id).cloned().unwrap_or_default();
    let kind = ComponentKind::of(&el).unwrap_or(ComponentKind::SheetSet);
    let source = Source { db, id, el: &el };
    let (title, rows) = match kind {
        ComponentKind::SheetSet => (
            format!("{} - {}", crate::t!("Sheet Set Properties"), source.prop("Name")),
            source.sheet_set_rows(set),
        ),
        ComponentKind::Subset => (
            format!("{} - {}", crate::t!("Subset Properties"), source.prop("Name")),
            source.subset_rows(),
        ),
        ComponentKind::Sheet => (
            format!(
                "{} - {}",
                crate::t!("Sheet Properties"),
                ss::number_and_title(&el)
            ),
            source.sheet_rows(),
        ),
    };
    // A sheet shows the set's sheet properties, with its own value when set.
    let custom = match kind {
        ComponentKind::Sheet => {
            let own = ss::custom_properties(&el);
            ss::custom_properties(db.sheet_set())
                .into_iter()
                .filter(|(_, _, f)| f & ss::CUSTOM_SHEET_PROP != 0)
                .map(|(n, v, f)| {
                    let value = own
                        .iter()
                        .find(|(o, _, _)| *o == n)
                        .map(|(_, v, _)| v.clone())
                        .unwrap_or(v);
                    (n, value, f)
                })
                .collect()
        }
        ComponentKind::SheetSet => ss::custom_properties(&el),
        ComponentKind::Subset => Vec::new(),
    };
    Properties {
        set,
        component: id.to_string(),
        kind,
        title,
        rows,
        custom,
        adding: None,
        template: None,
        callouts: None,
        label_block: None,
        wizard: None,
        error: None,
    }
}

/// A List of Blocks edit: deleted blocks leave the set and every category,
/// new ones join the set. Returns the ids of the checked blocks.
pub(super) fn apply_block_list(db: &mut SheetSetDatabase, c: &Category) -> Vec<String> {
    if !c.removed.is_empty() {
        let cats: Vec<(String, String, Vec<String>)> = db
            .view_categories()
            .iter()
            .map(|k| {
                (
                    k.id().to_string(),
                    k.prop("Name").unwrap_or("").to_string(),
                    db.category_blocks(k.id()),
                )
            })
            .collect();
        for (id, name, blocks) in cats {
            let kept: Vec<String> = blocks
                .into_iter()
                .filter(|b| !c.removed.contains(b))
                .collect();
            db.set_view_category(Some(&id), &name, &kept);
        }
        for id in &c.removed {
            db.remove(id);
        }
    }
    let mut used = Vec::new();
    for (id, _, on) in &c.blocks {
        let id = match id.strip_prefix("new:") {
            Some(spec) => {
                let mut p = spec.splitn(3, '|');
                let (file, block, handle) = (
                    p.next().unwrap_or(""),
                    p.next().unwrap_or(""),
                    p.next().unwrap_or(""),
                );
                match db.add_callout_block(file, block, handle) {
                    Some(id) => id,
                    None => continue,
                }
            }
            None => id.clone(),
        };
        if *on {
            used.push(id);
        }
    }
    used
}

/// The label block for views (`DefLabelBlk`): a block record reference,
/// stored like a callout block.
fn set_label_block(db: &mut SheetSetDatabase, component: &str, file: &str, name: &str, handle: &str) {
    if !db.set_file_reference(component, "DefLabelBlk", file) {
        return;
    }
    let Some(r) = db.find_mut(component).and_then(|el| el.named_mut("DefLabelBlk")) else {
        return;
    };
    r.name = "AcSmAcDbBlockRecordReference".into();
    for (key, value) in r.attrs.iter_mut() {
        if key == "clsid" {
            *value = ss::CLSID_BLOCK_RECORD_REFERENCE.into();
        }
    }
    r.set_prop("AcDbHandle", handle);
    r.set_prop("Name", name);
}

/// Write a Properties dialog back into its component.
pub(super) fn write_properties(db: &mut SheetSetDatabase, p: &Properties) {
    for r in &p.rows {
        match &r.key {
            RowKey::Prop(name) => {
                if let Some(el) = db.find_mut(&p.component) {
                    el.set_prop(name, &r.value);
                }
            }
            RowKey::Folder(name) | RowKey::File(name) => {
                let typed = r.value.trim();
                // Only a changed value is the user's own choice: the others
                // come from the file of the set.
                if db.file_reference(&p.component, name).unwrap_or_default() != typed {
                    crate::servers::allow_chosen(Path::new(typed));
                }
                db.set_file_reference(&p.component, name, typed);
            }
            RowKey::PromptTemplate => {
                // The set keeps it as an int (1), a subset as a short (-1).
                if let Some(el) = db.find_mut(&p.component) {
                    el.remove_named("PromptForDwt");
                    match (r.value == "Yes", p.kind) {
                        (true, ComponentKind::SheetSet) => el.set_prop_vt("PromptForDwt", 3, "1"),
                        (true, _) => el.set_prop_vt("PromptForDwt", 2, "-1"),
                        _ => {}
                    }
                }
            }
            RowKey::Publish => {
                if let Some(el) = db.find_mut(&p.component) {
                    if r.value == "Do Not Publish Sheets" {
                        el.set_prop_vt("OverrideSheetPublish", 2, "-1");
                    } else {
                        el.remove_named("OverrideSheetPublish");
                    }
                }
            }
            RowKey::Template | RowKey::Callouts | RowKey::LabelBlock | RowKey::ReadOnly => {}
        }
    }
    if let Some(c) = &p.callouts {
        apply_block_list(db, c);
    }
    if let Some((file, name, handle)) = &p.label_block {
        set_label_block(db, &p.component, file, name, handle);
    }
    if let Some((file, name)) = &p.template {
        db.set_layout_reference(
            &p.component,
            "DefDwtLayout",
            &LayoutReference {
                file_name: file.clone(),
                name: name.clone(),
                handle: String::new(),
            },
        );
    }
    match p.kind {
        ComponentKind::SheetSet => {
            if let Some(el) = db.find_mut(&p.component) {
                let old: Vec<String> = ss::custom_properties(el)
                    .into_iter()
                    .map(|(n, _, _)| n)
                    .collect();
                for n in old
                    .iter()
                    .filter(|n| !p.custom.iter().any(|(c, _, _)| c == *n))
                {
                    ss::remove_custom_property(el, n);
                }
                for (n, v, f) in &p.custom {
                    ss::set_custom_property(el, n, v, *f);
                }
            }
        }
        ComponentKind::Sheet => {
            if let Some(el) = db.find_mut(&p.component) {
                for (n, v, f) in &p.custom {
                    ss::set_custom_property(el, n, v, *f);
                }
            }
        }
        ComponentKind::Subset => {}
    }
}
