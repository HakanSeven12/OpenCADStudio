//! Up and Down in the lists of the Sheet Set Manager, the Point Cloud
//! Manager, Geometry Cleanup, the Traverse Editor, the Design Center and the
//! Layer Walk, after a click in the list. One panel has the keys at a time:
//! the one clicked last, with the Files palette, External References and the
//! Layer manager.

use iced::advanced::widget::operation::{Focusable, Outcome};
use iced::advanced::widget::{Id, Operation};
use iced::widget::operation::scroll_to;
use iced::widget::scrollable::AbsoluteOffset;
use iced::Task;

use crate::app::{Message, OpenCADStudio};
use crate::modules::civil::traverse::Cell;
use crate::ui::dock::PanelId;
use crate::ui::list_keys::step;
use crate::ui::messages::ArrowKey;
use crate::ui::traverse_editor::{cell_id, TraverseMsg, ROWS_SCROLL};
use crate::ui::window::design_center::{self, DesignCenterMsg};
use crate::ui::window::geometry_cleanup::{self, GeometryCleanupMsg};
use crate::ui::window::pc_manager::{self, PcManagerMsg};
use crate::ui::window::sheet_set::{self, SheetSetMsg, SsmTab};

/// Every panel whose list takes Up and Down after a click in it. The first
/// three have their own functions for the keys.
const PANELS: [PanelId; 10] = [
    PanelId::Layers,
    PanelId::Files,
    PanelId::ExternalReferences,
    PanelId::SheetSetManager,
    PanelId::PointCloudManager,
    PanelId::GeometryCleanup,
    PanelId::TraverseEditor,
    PanelId::DesignCenter,
    PanelId::SurfaceExplorer,
    PanelId::Laywalk,
];

impl OpenCADStudio {
    /// The panel whose list has the keys.
    pub(in crate::app) fn panel_list_with_keys(&self) -> Option<PanelId> {
        PANELS
            .into_iter()
            .find(|panel| self.panel_list_has_keys(*panel))
    }

    /// After a message: when a click gave another list the keys, `before`,
    /// the panel that had them, loses them. So the last click wins, and no
    /// panel has to know the others.
    pub(in crate::app) fn settle_panel_list_keys(&mut self, before: Option<PanelId>) {
        let Some(before) = before else {
            return;
        };
        if PANELS
            .into_iter()
            .any(|panel| panel != before && self.panel_list_has_keys(panel))
        {
            self.panel_list_release_keys(before);
        }
    }

    /// Takes the keys from all these lists.
    pub(in crate::app) fn panel_lists_release_keys(&mut self) {
        for panel in PANELS {
            self.panel_list_release_keys(panel);
        }
    }

    /// Whether the list of `panel` has the keys. Each drawing has a Layer
    /// manager, a Traverse Editor and a Layer Walk of its own: one that
    /// another drawing hides counts too, or it would come back with the keys.
    fn panel_list_has_keys(&self, panel: PanelId) -> bool {
        let palettes = &self.palettes;
        match panel {
            PanelId::Layers => self.tabs.iter().any(|tab| tab.layers.keys_active),
            PanelId::Files => palettes.files_palette.keys_active,
            PanelId::ExternalReferences => self.xref_ui.xref_manager.keys_active,
            PanelId::SheetSetManager => self.sheet_sets.sheet_set.list_keys.active,
            PanelId::PointCloudManager => palettes.pc_manager.list_keys.active,
            PanelId::GeometryCleanup => palettes.geometry_cleanup.keys_active,
            PanelId::SurfaceExplorer => palettes.surface_explorer.keys_active,
            PanelId::TraverseEditor => std::iter::once(&palettes.traverse)
                .chain(palettes.traverse_docs.values())
                .any(|editor| editor.list_keys.active),
            PanelId::DesignCenter => self
                .dialogs
                .design_center
                .as_ref()
                .is_some_and(|state| state.source_keys.active || state.kind_keys.active),
            PanelId::Laywalk => self
                .tabs
                .iter()
                .filter_map(|tab| tab.layer_walk.as_ref())
                .any(|walk| walk.list_focused),
            _ => false,
        }
    }

    /// Takes the keys from the list of `panel`. Does nothing for a panel
    /// that is not one of these.
    pub(in crate::app) fn panel_list_release_keys(&mut self, panel: PanelId) {
        let palettes = &mut self.palettes;
        match panel {
            PanelId::Layers => {
                for tab in &mut self.tabs {
                    tab.layers.keys_active = false;
                }
            }
            PanelId::Files => palettes.files_palette.keys_active = false,
            PanelId::ExternalReferences => self.xref_ui.xref_manager.keys_active = false,
            PanelId::SheetSetManager => self.sheet_sets.sheet_set.list_keys.active = false,
            PanelId::PointCloudManager => palettes.pc_manager.list_keys.active = false,
            PanelId::GeometryCleanup => palettes.geometry_cleanup.keys_active = false,
            PanelId::SurfaceExplorer => palettes.surface_explorer.keys_active = false,
            PanelId::TraverseEditor => {
                palettes.traverse.list_keys.active = false;
                for editor in palettes.traverse_docs.values_mut() {
                    editor.list_keys.active = false;
                }
            }
            PanelId::DesignCenter => {
                if let Some(state) = self.dialogs.design_center.as_mut() {
                    state.release_keys();
                }
            }
            PanelId::Laywalk => {
                for walk in self
                    .tabs
                    .iter_mut()
                    .filter_map(|tab| tab.layer_walk.as_mut())
                {
                    walk.list_focused = false;
                }
            }
            _ => {}
        }
    }

    /// Up or Down for the list that has the keys. `None` leaves the key to
    /// the rest of the app.
    pub(in crate::app) fn panel_lists_arrow(
        &mut self,
        direction: ArrowKey,
    ) -> Option<Task<Message>> {
        PANELS
            .into_iter()
            .find_map(|panel| self.panel_list_arrow(panel, direction))
    }

    /// Up or Down in the list of `panel`, when it has the keys: selects the
    /// row above or below as a click does, and scrolls the list to it.
    pub(in crate::app) fn panel_list_arrow(
        &mut self,
        panel: PanelId,
        direction: ArrowKey,
    ) -> Option<Task<Message>> {
        if !matches!(direction, ArrowKey::Up | ArrowKey::Down) || !self.dock_panel_visible(panel) {
            return None;
        }
        match panel {
            PanelId::SheetSetManager => self.sheet_set_arrow(direction),
            PanelId::PointCloudManager => self.pc_manager_arrow(direction),
            PanelId::GeometryCleanup => self.geometry_cleanup_arrow(direction),
            PanelId::TraverseEditor => self.traverse_arrow(direction),
            PanelId::DesignCenter => self.design_center_arrow(direction),
            PanelId::Laywalk => self.layer_walk_arrow(direction),
            _ => None,
        }
    }

    fn sheet_set_arrow(&mut self, direction: ArrowKey) -> Option<Task<Message>> {
        let manager = &self.sheet_sets.sheet_set;
        // The other pages have no row that a click selects.
        if !manager.list_keys.active || manager.dialog.is_some() || manager.tab != SsmTab::SheetList
        {
            return None;
        }
        let ids: Vec<String> = manager
            .sheet_rows()
            .iter()
            .map(|row| row.el.id().to_string())
            .collect();
        let at = row_of(&ids, manager.selected.as_ref());
        self.step_rows(ids, at, direction, |app, id, row, count| {
            let select = app.on_sheet_set(SheetSetMsg::Select(id));
            let keys = &mut app.sheet_sets.sheet_set.list_keys;
            // The heading is a row of the scrolled list too.
            let scroll = keys.show_row(sheet_set::list_id(), row + 1, count + 1);
            Task::batch([select, scroll])
        })
    }

    fn pc_manager_arrow(&mut self, direction: ArrowKey) -> Option<Task<Message>> {
        let manager = &self.palettes.pc_manager;
        if !manager.list_keys.active {
            return None;
        }
        let scene = &self.tabs[self.active_tab].scene;
        let keys: Vec<String> = pc_manager::lines(
            manager,
            &scene.session.document,
            &scene.selected_handles_in_order(),
        )
        .into_iter()
        .map(|line| line.key)
        .collect();
        let at = row_of(&keys, manager.selected.as_ref());
        self.step_rows(keys, at, direction, |app, key, row, count| {
            let select = app.update_pc_manager(PcManagerMsg::Select(key));
            let keys = &mut app.palettes.pc_manager.list_keys;
            // The heading is a row of the scrolled list too.
            let scroll = keys.show_row(pc_manager::list_id(), row + 1, count + 1);
            Task::batch([select, scroll])
        })
    }

    fn geometry_cleanup_arrow(&mut self, direction: ArrowKey) -> Option<Task<Message>> {
        let palette = &self.palettes.geometry_cleanup;
        // While a scan runs the list is not shown.
        if !palette.keys_active || palette.dialog.is_some() || palette.job.is_some() {
            return None;
        }
        let errors =
            geometry_cleanup::rows(palette, self.geometry_cleanup_scan_here(self.active_tab)?);
        let at = row_of(&errors, palette.picked.as_ref());
        self.step_rows(errors, at, direction, |app, error, _, _| {
            let pick = app.on_geometry_cleanup(GeometryCleanupMsg::Pick(error));
            Task::batch([pick, app.geometry_cleanup_show_row(error)])
        })
    }

    /// Scrolls the Geometry Cleanup list to show error `index`. Its lines
    /// have more than one height, and only those in view are built.
    fn geometry_cleanup_show_row(&mut self, index: usize) -> Task<Message> {
        let palette = &self.palettes.geometry_cleanup;
        let (offset, height) = palette.scroll;
        let offset = self
            .geometry_cleanup_scan_here(self.active_tab)
            .and_then(|scan| {
                geometry_cleanup::offset_to_show(
                    &geometry_cleanup::lines(palette, scan),
                    geometry_cleanup::Line::Error(index),
                    offset,
                    height,
                )
            });
        let Some(offset) = offset else {
            return Task::none();
        };
        // Known at once: the lines to build, and the next key, need it.
        self.palettes.geometry_cleanup.scroll.0 = offset;
        scroll_to(
            geometry_cleanup::list_id(),
            AbsoluteOffset { x: 0.0, y: offset },
        )
    }

    /// A click puts the cursor in a cell with no message to the app, so the
    /// cells are asked first: with one open, the key does not leave its row.
    fn traverse_arrow(&mut self, direction: ArrowKey) -> Option<Task<Message>> {
        let editor = &self.palettes.traverse;
        if !editor.list_keys.active
            || editor.menu.is_some()
            || editor.pending.is_some()
            || self.palettes.traverse_settings.is_some()
        {
            return None;
        }
        let cells = (0..editor.rows.len())
            .flat_map(|row| Cell::ALL.into_iter().map(move |cell| cell_id(row, cell)))
            .collect();
        let open = iced::advanced::widget::operate(OpenCell { cells, open: false });
        Some(open.then(move |open| {
            if open {
                Task::none()
            } else {
                Task::done(Message::Traverse(TraverseMsg::Step(direction)))
            }
        }))
    }

    /// Selects the traverse row above or below.
    pub(in crate::app) fn traverse_step(&mut self, direction: ArrowKey) -> Task<Message> {
        let editor = &self.palettes.traverse;
        let count = editor.rows.len();
        if !editor.list_keys.active {
            return Task::none();
        }
        let Some(row) = step(Some(editor.selected), count, 1, direction) else {
            return Task::none();
        };
        let select = self.on_traverse(TraverseMsg::Select(row));
        let scroll = self
            .palettes
            .traverse
            .list_keys
            .view
            .as_mut()
            .and_then(|view| Some((view.offset_for_row(row, count)?, view)));
        let Some((offset, view)) = scroll else {
            return select;
        };
        // Known at once, for the next key before the list reports back.
        view.offset = offset;
        // Up or down only: the rows keep their sideways place.
        let scroll = scroll_to(
            Id::new(ROWS_SCROLL),
            AbsoluteOffset {
                x: None,
                y: Some(offset),
            },
        );
        Task::batch([select, scroll])
    }

    /// Up or Down in the Design Center's list clicked last: the drawings or
    /// the kinds.
    fn design_center_arrow(&mut self, direction: ArrowKey) -> Option<Task<Message>> {
        let state = self.dialogs.design_center.as_ref()?;
        let in_sources = state.source_keys.active;
        if !in_sources && !state.kind_keys.active {
            return None;
        }
        let (at, count) = if in_sources {
            (state.source, state.sources.len())
        } else {
            (state.kind, design_center::KINDS.len())
        };
        self.step_rows(
            (0..count).collect(),
            Some(at),
            direction,
            |app, to, _, _| {
                let select = app.on_design_center(if in_sources {
                    DesignCenterMsg::Source(to)
                } else {
                    DesignCenterMsg::Kind(to)
                });
                let Some(state) = app.dialogs.design_center.as_mut() else {
                    return select;
                };
                let scroll = if in_sources {
                    state
                        .source_keys
                        .show_row(design_center::source_list_id(), to, count)
                } else {
                    state
                        .kind_keys
                        .show_row(design_center::kind_list_id(), to, count)
                };
                Task::batch([select, scroll])
            },
        )
    }

    /// Goes from row `at` to the one above or below of `rows`, the rows in
    /// the order shown, and gives it to `select` with its place and their
    /// count. At the first or the last row the key does nothing, but it is
    /// still the list's; a list with no rows leaves it to the app.
    fn step_rows<T>(
        &mut self,
        mut rows: Vec<T>,
        at: Option<usize>,
        direction: ArrowKey,
        select: impl FnOnce(&mut Self, T, usize, usize) -> Task<Message>,
    ) -> Option<Task<Message>> {
        let count = rows.len();
        if count == 0 {
            return None;
        }
        Some(match step(at, count, 1, direction) {
            Some(row) => select(self, rows.swap_remove(row), row, count),
            None => Task::none(),
        })
    }
}

/// The place of the selected row among those shown.
fn row_of<T: PartialEq>(rows: &[T], selected: Option<&T>) -> Option<usize> {
    rows.iter().position(|row| Some(row) == selected)
}

/// Whether one of `cells` has the cursor.
struct OpenCell {
    cells: std::collections::HashSet<Id>,
    open: bool,
}

impl Operation<bool> for OpenCell {
    fn focusable(&mut self, id: Option<&Id>, _bounds: iced::Rectangle, state: &mut dyn Focusable) {
        self.open |= state.is_focused() && id.is_some_and(|id| self.cells.contains(id));
    }

    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<bool>)) {
        operate(self);
    }

    fn finish(&self) -> Outcome<bool> {
        Outcome::Some(self.open)
    }
}
