//! The dialogs of the Sheet Set Manager: their fields, buttons and file
//! pickers.

use super::*;

/// Asks for a folder; `then` gets it, `None` when the user gave none.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn pick_folder(
    then: impl Fn(Option<PathBuf>) -> SheetSetMsg + Send + 'static,
) -> Task<Message> {
    Task::perform(
        async {
            crate::sys::file_dialog()
                .set_title(crate::t!("Browse for Folder").as_ref())
                .pick_folder()
                .await
                .map(|h| crate::sys::handle_path(&h))
        },
        move |p| Message::SheetSet(then(p)),
    )
}

/// Asks for a file of one of `filters` (label and extensions) under `title`;
/// `then` gets it, `None` when the user gave none.
pub(super) fn pick_drawing(
    title: std::borrow::Cow<'static, str>,
    filters: &[(std::borrow::Cow<'static, str>, &'static [&'static str])],
    then: impl Fn(Option<PathBuf>) -> SheetSetMsg + Send + 'static,
) -> Task<Message> {
    let filters = filters.to_vec();
    Task::perform(
        async move {
            let mut dialog = crate::sys::file_dialog().set_title(title.as_ref());
            for (label, extensions) in filters {
                dialog = dialog.add_filter(label.as_ref(), extensions);
            }
            dialog
                .pick_file()
                .await
                .map(|h| crate::sys::handle_path(&h))
        },
        move |p| Message::SheetSet(then(p)),
    )
}

/// Asks for the drawings whose layouts are imported.
pub(super) fn browse_import_drawings() -> Task<Message> {
    Task::perform(
        async {
            crate::sys::file_dialog()
                .set_title(crate::t!("Select Drawing").as_ref())
                .add_filter(crate::t!("Drawing (*.dwg)").as_ref(), &["dwg", "DWG"])
                .pick_files()
                .await
                .map(|hs| hs.iter().map(crate::sys::handle_path).collect::<Vec<_>>())
                .unwrap_or_default()
        },
        |p| Message::SheetSet(SheetSetMsg::ImportAdd(p)),
    )
}

pub(super) fn browse_block_drawing() -> Task<Message> {
    pick_drawing(
        crate::t!("Select Drawing"),
        &[
            (crate::t!("Drawing (*.dwg)"), &["dwg", "DWG", "dwt", "DWT"]),
        ],
        SheetSetMsg::SelectBlockPicked,
    )
}

pub(super) fn browse_sheet_template() -> Task<Message> {
    pick_drawing(
        crate::t!("Select Layout as Sheet Template"),
        &[
            (crate::t!("Drawing Template (*.dwt)"), &["dwt", "DWT"]),
            (crate::t!("Drawing (*.dwg)"), &["dwg", "DWG"]),
        ],
        SheetSetMsg::TemplatePicked,
    )
}

impl OpenCADStudio {
    pub(super) fn set_custom_value(&mut self, k: usize, v: String) {
        if let Some(SsDialog::Properties(p)) = self.sheet_sets.sheet_set.dialog.as_mut() {
            if let Some(c) = p.custom.get_mut(k) {
                c.1 = v;
            }
        }
    }

    /// A row to type a new custom property in.
    pub(super) fn start_custom_property(&mut self) {
        if let Some(SsDialog::Properties(p)) = self.sheet_sets.sheet_set.dialog.as_mut() {
            let mut n = 1;
            while p.custom.iter().any(|(name, _, _)| *name == format!("New Name ({n})")) {
                n += 1;
            }
            p.adding = Some((format!("New Name ({n})"), "Value".into(), false));
        }
    }

    /// Opens a drawing of the Model Views tab on its views.
    pub(super) fn see_model_views(&mut self, path: String) -> Task<Message> {
        if let Err(task) = self.load_model_views(&path) {
            return task;
        }
        self.sheet_sets.sheet_set.open_drawings.insert(ss::path_key(&path));
        Task::none()
    }

    pub(super) fn block_list_delete(&mut self) {
        if let Some(SsDialog::BlockList(b)) = self.sheet_sets.sheet_set.dialog.as_mut() {
            if let Some(k) = b.selected.take().filter(|k| *k < b.blocks.len()) {
                b.blocks.remove(k);
            }
        }
    }

    /// The category's block list.
    pub(super) fn open_category_blocks(&mut self) {
        if let Some(SsDialog::Category(c)) = self.sheet_sets.sheet_set.dialog.take() {
            let blocks = c.blocks.iter().map(|(id, label, _)| (id.clone(), label.clone())).collect();
            self.sheet_sets.sheet_set.dialog = Some(SsDialog::BlockList(BlockList { category: Box::new(c), blocks, selected: None, preview: None, properties: None }));
        }
    }

    /// Takes the component `id` out of the current set.
    pub(super) fn remove_component(&mut self, id: String) {
        if let Some(db) = self.sheet_sets.sheet_set.db_mut() {
            db.remove(&id);
        }
        self.save_current_sheet_set();
    }

    /// Takes the custom property being typed into the list.
    pub(super) fn add_custom_property(&mut self) {
        if let Some(SsDialog::Properties(p)) = self.sheet_sets.sheet_set.dialog.as_mut() {
            if let Some((name, value, sheet)) = p.adding.take() {
                let name = name.trim().to_string();
                if name.is_empty() {
                    p.error = Some(crate::t!("The name cannot be empty.").into_owned());
                } else if p.custom.iter().any(|(n, _, _)| n.eq_ignore_ascii_case(&name)) {
                    p.error = Some(crate::t!("A custom property with this name already exists.").into_owned());
                } else {
                    p.error = None;
                    let flags = if sheet { ss::CUSTOM_SHEET_PROP } else { ss::CUSTOM_SHEET_SET_PROP };
                    p.custom.push((name, value, flags));
                }
            }
        }
    }

    /// The wizard's Properties button: the dialog on its draft.
    pub(super) fn open_wizard_properties(&mut self) {
        if let Some(SsDialog::Wizard(mut w)) = self.sheet_sets.sheet_set.dialog.take() {
            crate::ui::window::sheet_set::sync_wizard_draft(&mut w);
            let set = w.draft.sheet_set().id().to_string();
            let mut p = build_properties(&w.draft, &set, None);
            // The set is not written yet: show where it will be.
            for row in &mut p.rows {
                match row.key {
                    RowKey::ReadOnly if row.label == "Sheet set data file" => {
                        row.value = crate::ui::window::sheet_set::wizard_dst_path(&w)
                    }
                    RowKey::Folder(_) if row.value.is_empty() => row.value = w.folder.clone(),
                    _ => {}
                }
            }
            p.wizard = Some(Box::new(w));
            self.sheet_sets.sheet_set.dialog = Some(SsDialog::Properties(p));
        }
    }

    /// A check box of the open dialog.
    pub(super) fn toggle_dialog_field(&mut self, field: FieldId, v: bool) {
        let parent_folder = match self.sheet_sets.sheet_set.dialog.as_ref() {
            Some(SsDialog::Form(f)) if f.kind == FormKind::NewSubset => {
                self.sheet_sets.sheet_set.sets.get(f.set).map(|db| sheet_folder_of(db, &f.component)).unwrap_or_default()
            }
            _ => String::new(),
        };
        match (field, self.sheet_sets.sheet_set.dialog.as_mut()) {
            (FieldId::Hierarchy, Some(SsDialog::Wizard(w))) => w.hierarchy = v,
            (FieldId::Hierarchy, Some(SsDialog::Form(f))) => {
                f.hierarchy = v;
                f.folder = if v { Path::new(&parent_folder).join(f.title.trim()).to_string_lossy().to_string() } else { parent_folder };
            }
            (FieldId::Publish, Some(SsDialog::Form(f))) => f.publish = v,
            (FieldId::OpenAfter, Some(SsDialog::Form(f))) => f.open_after = v,
            (FieldId::ImportPrefix, Some(SsDialog::Form(f))) => f.prefix = v,
            (FieldId::ImportRow(k), Some(SsDialog::Form(f))) => {
                if let Some(r) = f.rows.get_mut(k) {
                    r.on = v && !r.taken;
                }
            }
            (FieldId::RenameOption(k), Some(SsDialog::Form(f))) => {
                f.rename[k] = v;
                // A prefix needs its "Sheet title" option.
                if !f.rename[0] {
                    f.rename[1] = false;
                }
                if !f.rename[2] {
                    f.rename[3] = false;
                }
                crate::ui::window::sheet_set::follow_rename(f);
            }
            (FieldId::CategoryBlock(k), Some(SsDialog::Category(c))) => {
                if let Some(b) = c.blocks.get_mut(k) {
                    b.2 = v;
                }
            }
            (FieldId::Row(r), Some(SsDialog::Properties(p))) => {
                if let Some(row) = p.rows.get_mut(r) {
                    row.value = if v { "Publish by Sheet 'Include for Publish' Setting" } else { "Do Not Publish Sheets" }.into();
                }
            }
            _ => {}
        }
    }

    pub(super) fn select_block_check(&mut self, k: usize, v: bool) {
        let picked = match self.sheet_sets.sheet_set.dialog.as_ref() {
            Some(SsDialog::SelectBlock(b)) => b.names.get(k).map(|n| (b.file.clone(), n.0.clone())),
            _ => None,
        };
        // The block just checked is previewed.
        let preview = picked.and_then(|(file, name)| self.block_preview(&file, &name));
        if let Some(SsDialog::SelectBlock(b)) = self.sheet_sets.sheet_set.dialog.as_mut() {
            if let Some(n) = b.names.get_mut(k) {
                n.2 = v;
            }
            b.preview = preview;
        }
    }

    /// Whether the whole drawing is the block, or the ones checked.
    pub(super) fn select_block_whole(&mut self, v: bool) {
        let file = match self.sheet_sets.sheet_set.dialog.as_ref() {
            Some(SsDialog::SelectBlock(b)) => b.file.clone(),
            _ => String::new(),
        };
        let preview = if v && !file.is_empty() { self.block_preview(&file, "") } else { None };
        if let Some(SsDialog::SelectBlock(b)) = self.sheet_sets.sheet_set.dialog.as_mut() {
            b.whole = v;
            b.preview = preview;
        }
    }

    pub(super) fn block_list_add(&mut self) {
        if let Some(SsDialog::BlockList(b)) = self.sheet_sets.sheet_set.dialog.take() {
            self.sheet_sets.sheet_set.dialog = Some(SsDialog::SelectBlock(SelectBlock {
                list: Box::new(b),
                file: String::new(),
                whole: true,
                names: Vec::new(),
                preview: None,
                error: None,
                label: false,
            }));
        }
    }

    /// Shows the preview of row `k` of the block list.
    pub(super) fn block_list_select(&mut self, k: usize) -> Task<Message> {
        let target = match self.sheet_sets.sheet_set.dialog.as_ref() {
            Some(SsDialog::BlockList(b)) => b.blocks.get(k).and_then(|(id, _)| self.listed_block(b.category.set, id)),
            _ => None,
        };
        // A whole drawing taken as a block shows its model space.
        let mut preview = None;
        if let Some((file, name)) = target {
            let whole = match self.drawing_or_read(&file, SheetSetMsg::BlockListSelect(k)) {
                Ok(doc) => doc.block_records.get(&name).is_none(),
                Err(task) => return task,
            };
            preview = self.block_preview(&file, if whole { "" } else { &name });
        }
        if let Some(SsDialog::BlockList(b)) = self.sheet_sets.sheet_set.dialog.as_mut() {
            b.selected = Some(k);
            b.preview = preview;
        }
        Task::none()
    }
}
