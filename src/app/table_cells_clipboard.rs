//! Copy, cut and paste of picked table cells.

use iced::Task;

use crate::app::{Message, OpenCADStudio};
use crate::entities::table::CopiedCells;

/// The table cells last copied.
#[derive(Clone, Debug)]
pub(crate) struct CopiedTableCells {
    cells: CopiedCells,
    /// The document (tab id) they were copied from.
    source_tab: u64,
    /// The text put on the system clipboard with them, hashed: text there
    /// that differs was copied since, and is what a paste takes.
    pub(in crate::app) hash: u64,
}

impl OpenCADStudio {
    /// Copies the picked cells. `None` when no table cell is picked.
    pub(in crate::app) fn copy_table_cells(&mut self, i: usize) -> Option<Task<Message>> {
        let tab = &self.tabs[i];
        let picked = tab.scene.session.selection_set.table_cells?;
        let cells = CopiedCells::read(
            &tab.scene.session.document,
            picked.table,
            picked.range(),
        )?;
        let text = cells.text();
        self.copied.table_cells = Some(CopiedTableCells {
            cells,
            source_tab: tab.id,
            hash: Self::clipboard_text_hash(&text),
        });
        // Objects copied before are no longer what a paste brings.
        self.copied.clipboard.clear();
        self.copied.system_clipboard_hash = None;
        self.command_line
            .push_info(crate::t!("Table cells copied to clipboard.").as_ref());
        Some(crate::sys::clipboard_write(text))
    }

    /// Copies the picked cells, then clears them.
    pub(in crate::app) fn cut_table_cells(&mut self, i: usize) -> Option<Task<Message>> {
        let copy = self.copy_table_cells(i)?;
        let clear = self
            .dispatch_table_cells("_TCELLCLEAR", i)
            .unwrap_or_else(Task::none);
        Some(Task::batch([copy, clear]))
    }

    /// Puts the copied cells into the picked ones.
    pub(in crate::app) fn paste_copied_table_cells(&mut self) {
        let i = self.active_tab;
        let (Some(copied), Some(picked)) = (
            self.copied.table_cells.clone(),
            self.tabs[i].scene.session.selection_set.table_cells,
        ) else {
            return;
        };
        let handle = picked.table;
        let document = &self.tabs[i].scene.session.document;
        if self.tabs[i].scene.is_layer_locked(handle)
            || !copied.cells.fits(document, handle, picked.range())
        {
            return;
        }
        let same_drawing = copied.source_tab == self.tabs[i].id;
        self.push_undo_snapshot(i, "TABLE CELL");
        copied.cells.paste(
            &mut self.tabs[i].scene.session.document,
            handle,
            picked.range(),
            same_drawing,
        );
        self.tabs[i]
            .scene
            .bump_entities(&[(handle, crate::scene::ChangeKind::Modified)]);
        self.tabs[i].dirty = true;
        self.finish_pending_history(i);
        self.refresh_properties();
    }
}
