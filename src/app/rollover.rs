//! The tooltip with the properties of the object under the pointer. It
//! stays while the pointer is on the object, in the box or on its way there,
//! and its values can be changed.
//!
//! It holds a Properties panel of its own. While a message of one of its
//! rows runs, that panel is in the place of the palette's, so the change is
//! made to the object in the tooltip and not to the selected one.

use document::Handle;
use iced::{Point, Task, Vector};

use super::OpenCADStudio;
use crate::scene::pick::selection_state::MenuPlacement;
use crate::ui::cui::object_props::Which;
use crate::ui::message::Message;
use crate::ui::properties::{PropBox, PropMsg, PropertiesPanel, RolloverMsg};
use crate::ui::style::anno_object_scale::AnnoObjectMsg;
use crate::ui::window::shortcuts::ShortcutMsg;

/// How far beside the way to the box the pointer may go, in pixels.
const DRIFT: f32 = 16.0;
/// How far from the pointer the box opens.
const GAP: f32 = 14.0;
/// How long the pointer may be on a grip, in milliseconds, before the
/// tooltip makes room for what the grip shows.
const GRIP_REST_MS: u128 = 300;

/// What a tooltip is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    Object(Handle),
    /// The several objects selected; the pointer is on one of them.
    Selection(Handle),
    /// A face, edge or vertex of an object.
    Part(Handle, u32),
}

impl Target {
    /// What the pointer is on, selected or not.
    fn place(self) -> (Handle, Option<u32>) {
        match self {
            Target::Object(handle) | Target::Selection(handle) => (handle, None),
            Target::Part(handle, key) => (handle, Some(key)),
        }
    }
}

/// The tooltip on screen.
struct Tip {
    /// The drawing it is in.
    tab: u64,
    target: Target,
    panel: Box<PropertiesPanel>,
    /// Where the pointer was.
    anchor: Point,
    /// Where the box was fitted.
    placed: MenuPlacement,
    /// Where the user moved it.
    moved: Option<Point>,
    /// The pointer is in the box.
    over: bool,
    /// The pointer is out of the drawing.
    outside: bool,
    /// The view it was opened in.
    camera: u64,
    /// The drawing and the selection its values were read from.
    read: (u64, u64),
}

#[derive(Default)]
pub(super) struct Rollover {
    tip: Option<Box<Tip>>,
    /// Closed with its ✕ here: not again until the pointer has left.
    away: Option<(Handle, Option<u32>)>,
    /// While a row's message runs: whether the panels are to be rebuilt.
    running: Option<bool>,
    /// What the tooltip whose panel is in the place of the palette's is of.
    in_place: Option<Target>,
    /// The colour window was opened from the tooltip.
    picks_color: bool,
}

impl Rollover {
    /// Whether a rebuild of the Properties panel has to wait: the tooltip's
    /// is in its place.
    pub(super) fn puts_off_refresh(&mut self) -> bool {
        if let Some(asked) = self.running.as_mut() {
            *asked = true;
        }
        self.running.is_some()
    }

    /// Move the box by `delta`.
    pub(super) fn move_by(&mut self, delta: Vector) {
        if let Some(at) = self.tip.as_mut().and_then(|tip| tip.moved.as_mut()) {
            *at = Point::new((at.x + delta.x).max(0.0), (at.y + delta.y).max(0.0));
        }
    }
}

impl Tip {
    /// The object an edit is of, when it is not the selection.
    fn object(&self) -> Option<Handle> {
        match self.target {
            Target::Object(handle) => Some(handle),
            Target::Selection(_) | Target::Part(..) => None,
        }
    }

    /// Whether a list is open or a field has the keyboard.
    fn busy(&self) -> bool {
        let panel = &self.panel;
        panel.active_field.is_some()
            || panel.color_picker_open
            || panel.bg_color_picker_open
            || panel.open_color_field.is_some()
            || panel.hatch_pattern_picker_open
            || panel.edit_choice_open.is_some()
            || panel.open_block_picker.is_some()
            || panel.open_choice.is_some()
            || panel.combo_open
    }

    /// Whether `at` is between where the pointer was and the box.
    fn on_the_way(&self, at: Point) -> bool {
        let near = |a: f32, b: f32, v: f32| v >= a.min(b) - DRIFT && v <= a.max(b) + DRIFT;
        let Some(corner) = self.placed.get() else {
            return at.distance(self.anchor) <= GAP + DRIFT;
        };
        near(self.anchor.x, corner.x, at.x) && near(self.anchor.y, corner.y, at.y)
    }
}

impl OpenCADStudio {
    /// What the pointer rests on, when it can have a tooltip.
    fn rollover_target(&self, i: usize) -> Option<Target> {
        let scene = &self.tabs[i].scene;
        if let Some((handle, key)) = scene.part_hover() {
            return Some(Target::Part(handle, key));
        }
        let handle = scene.highlights.hover_highlight?;
        scene.session.document.get_entity(handle)?;
        // Selected alone, it is an object like any other.
        let selected = &scene.session.selection_set.selected;
        Some(if selected.len() > 1 && selected.contains(&handle) {
            Target::Selection(handle)
        } else {
            Target::Object(handle)
        })
    }

    /// Whether drawing `i` is at rest: no command, drag, menu or typing.
    fn rollover_allowed(&self, i: usize) -> bool {
        let Some(tab) = self.tabs.get(i) else {
            return false;
        };
        let dragging = {
            let sel = tab.scene.selection.borrow();
            // A window or lasso between its two clicks is a drag too.
            sel.input.left_dragging
                || sel.input.right_dragging
                || sel.input.middle_down
                || sel.gesture.box_anchor.is_some()
                || sel.gesture.poly_active
        };
        self.prefs.rollover_tips
            && i == self.active_tab
            && !tab.is_start
            && tab.active_cmd.is_none()
            && tab.active_grip.is_none()
            && !dragging
            && self.command_line.input.is_empty()
            && !self.context_menu_open()
            && !self.quad_open()
            && !self.client_pick_pending(i)
            && !self.editing_text_without_pick(i)
            && self.grip_edit.grip_popup.is_none()
            // One of the two at a time.
            && self.quick_box(i).is_none()
    }

    /// The pointer came to rest at `at` of drawing `i`: show the tooltip of
    /// what is there.
    pub(in crate::app) fn rollover_rest(&mut self, i: usize) {
        let target = self.rollover_target(i);
        self.rollover_away(target);
        let at = self.tabs[i].last_cursor_screen;
        if let Some(tip) = &self.rollover.tip {
            if Some(tip.target) == target || self.rollover_stays(at) {
                return;
            }
        }
        self.rollover.tip = None;
        let Some(target) = target.filter(|_| self.rollover.away.is_none()) else {
            return;
        };
        // A grip has a tip or a menu of its own there.
        let on_grip = self.grip_edit.grip_hover.is_some();
        #[cfg(not(target_arch = "wasm32"))]
        let on_grip = on_grip || self.plugins.plugin_grip_hover.is_some();
        if on_grip || !self.rollover_allowed(i) {
            return;
        }
        if matches!(target, Target::Selection(_)) && self.prefs.rollover_selection_set == 0 {
            return;
        }
        let Some(panel) = self.rollover_panel(i, target, 0) else {
            return;
        };
        let tip = Tip {
            tab: self.tabs[i].id,
            target,
            panel: Box::new(panel),
            anchor: at,
            placed: MenuPlacement::default(),
            moved: None,
            over: false,
            outside: false,
            camera: self.tabs[i].scene.epochs.camera_generation,
            read: self.rollover_source(i),
        };
        if self.rollover_box(i, &tip).has_rows(&tip.panel) {
            self.rollover.tip = Some(Box::new(tip));
        }
    }

    /// What the values of a tooltip in drawing `i` are read from, by its state.
    fn rollover_source(&self, i: usize) -> (u64, u64) {
        let scene = &self.tabs[i].scene;
        (scene.epochs.geometry_epoch, scene.session.selection_set.selection_generation)
    }

    /// The pointer is on `target`: one closed elsewhere may show again.
    fn rollover_away(&mut self, target: Option<Target>) {
        if self.rollover.away != target.map(Target::place) {
            self.rollover.away = None;
        }
    }

    /// Whether the user has hold of the tooltip, wherever the pointer is.
    fn rollover_held(&self) -> bool {
        let picks_color = self.rollover.picks_color && self.colors.color_picker.is_some();
        self.rollover
            .tip
            .as_ref()
            .is_some_and(|tip| tip.over || tip.moved.is_some() || tip.busy() || picks_color)
    }

    /// Whether the tooltip stays with the pointer at `at`, whatever is there.
    fn rollover_stays(&self, at: Point) -> bool {
        let near = |tip: &Tip| tip.on_the_way(at);
        self.rollover_held() || self.rollover.tip.as_deref().is_some_and(near)
    }

    /// The pointer left the drawing, for a panel or for the tooltip: which
    /// of the two shows once the messages of this move are in.
    pub(in crate::app) fn rollover_leave(&mut self) -> Task<Message> {
        let Some(tip) = self.rollover.tip.as_mut() else {
            return Task::none();
        };
        tip.outside = true;
        Task::done(Message::Rollover(RolloverMsg::Left))
    }

    /// The pointer moved over drawing `i`: close the tooltip it left.
    pub(in crate::app) fn rollover_move(&mut self, i: usize) {
        if self.rollover.tip.is_none() && self.rollover.away.is_none() {
            return;
        }
        let target = self.rollover_target(i);
        self.rollover_away(target);
        if let Some(tip) = self.rollover.tip.as_mut() {
            tip.outside = false;
        }
        let at = self.tabs[i].last_cursor_screen;
        let same = |tip: &Tip| Some(tip.target) == target;
        if !self.rollover.tip.as_deref().is_some_and(same) && !self.rollover_stays(at) {
            self.rollover.tip = None;
        }
    }

    /// After a message: close a tooltip that no longer belongs on screen.
    /// What was typed in it is applied first.
    pub(in crate::app) fn rollover_check(&mut self) -> Task<Message> {
        let Some(tip) = &self.rollover.tip else {
            return Task::none();
        };
        if self.rollover.running.is_some() {
            return Task::none();
        }
        let i = self.active_tab;
        let tab = &self.tabs[i];
        let there = tab.id == tip.tab
            && tip
                .panel
                .source_handles
                .iter()
                .all(|handle| tab.scene.session.document.get_entity(*handle).is_some());
        // The pointer stays on a grip: its own tip or menu comes.
        let on_grip = !tip.over
            && self
                .grip_edit
                .grip_hover
                .as_ref()
                .is_some_and(|hover| hover.started.elapsed().as_millis() > GRIP_REST_MS);
        let moved = tab.scene.epochs.camera_generation != tip.camera;
        if !there {
            self.rollover.tip = None;
        } else if moved || on_grip || !self.rollover_allowed(i) {
            return self.rollover_apply();
        } else if tip.read != self.rollover_source(i) {
            // Changed from elsewhere: an undo, another selection.
            let (target, vertex) = (tip.target, tip.panel.prop_vertex);
            let busy = tip.busy();
            let selected = &self.tabs[i].scene.session.selection_set.selected;
            let stands = match target {
                Target::Selection(handle) => selected.len() > 1 && selected.contains(&handle),
                Target::Object(_) | Target::Part(..) => true,
            };
            if !stands {
                self.rollover.tip = None;
            } else if !busy {
                let panel = self.rollover_panel(i, target, vertex);
                let read = self.rollover_source(i);
                self.rollover.tip = self.rollover.tip.take().zip(panel).map(|(mut tip, mut panel)| {
                    panel.expanded_groups = std::mem::take(&mut tip.panel.expanded_groups);
                    panel.selected_row = tip.panel.selected_row.take();
                    *tip.panel = panel;
                    tip.read = read;
                    tip
                });
            }
        }
        Task::none()
    }

    /// A press in the drawing, beside the tooltip: what was typed in it is
    /// applied, and it closes.
    pub(in crate::app) fn rollover_press_beside(&mut self) -> Task<Message> {
        if self.rollover.tip.is_none() || self.rollover.running.is_some() {
            return Task::none();
        }
        self.rollover_apply()
    }

    /// Close the tooltip; what was typed in it is applied.
    fn rollover_apply(&mut self) -> Task<Message> {
        let task = self.in_rollover(Self::commit_active_prop_field);
        self.rollover.tip = None;
        task
    }

    /// A key while a list of the tooltip is open, or has just closed: it is
    /// the list's, as in the palette.
    fn rollover_list_key(&mut self, msg: &Message) -> Option<Task<Message>> {
        let panel = &self.rollover.tip.as_ref()?.panel;
        let open =
            panel.open_block_picker.is_some() || panel.open_choice.is_some() || panel.combo_open;
        if !open && !self.block_dialogs.block_picker_dismissed {
            return None;
        }
        let i = self.active_tab;
        let mut tip = self
            .rollover
            .tip
            .take_if(|tip| tip.tab == self.tabs[i].id)?;
        std::mem::swap(&mut *self.tabs[i].properties, &mut *tip.panel);
        let task = self.intercept_property_list_key(msg);
        std::mem::swap(&mut *self.tabs[i].properties, &mut *tip.panel);
        self.rollover.tip = Some(tip);
        task
    }

    /// Esc with the tooltip open leaves an open list or field. Without one
    /// it closes the tooltip and does what it does without a tooltip.
    pub(in crate::app) fn rollover_key(&mut self, msg: &Message) -> Option<Task<Message>> {
        use crate::ui::command_line::CommandLineMsg;
        if let Some(task) = self.rollover_list_key(msg) {
            return Some(task);
        }
        let tip = self.rollover.tip.as_mut()?;
        let key = match msg {
            Message::Shortcut(ShortcutMsg::Pressed(key)) => key.as_str(),
            Message::CommandLine(CommandLineMsg::Escape) => "ESCAPE",
            _ => return None,
        };
        match key {
            "TAB" | "SHIFT+TAB" if tip.panel.active_field.is_some() => {
                let forward = key == "TAB";
                Some(self.in_rollover(|app| app.prop_tab(forward).unwrap_or_else(Task::none)))
            }
            "ESCAPE" if tip.busy() => {
                tip.panel.close_popups();
                tip.panel.edit_buf.clear();
                tip.panel.active_field = None;
                tip.panel.combo_open = false;
                Some(self.unfocus_widgets())
            }
            "ESCAPE" => {
                self.rollover.away = Some(tip.target.place());
                self.rollover.tip = None;
                None
            }
            _ => None,
        }
    }

    pub(in crate::app) fn on_rollover(&mut self, msg: RolloverMsg) -> Task<Message> {
        match msg {
            RolloverMsg::Row(msg) => return self.in_rollover(|app| app.update_prop(msg)),
            RolloverMsg::Color(msg) => {
                // The window shows the colour of the object of the tooltip.
                let object = self.rollover.tip.as_ref().and_then(|tip| tip.object());
                let before = std::mem::replace(&mut self.property_target_override, object);
                let task = self.update(Message::ColorWindow(msg));
                self.property_target_override = before;
                self.rollover.picks_color = true;
                if let Some(tip) = self.rollover.tip.as_mut() {
                    tip.panel.close_popups();
                }
                return task;
            }
            RolloverMsg::Scales => {
                let task = self.in_rollover(|app| {
                    let applied = app.commit_active_prop_field();
                    let opened = app.update_anno_object(AnnoObjectMsg::ScaleOpen);
                    Task::batch([applied, opened])
                });
                // The dialog has the object now.
                self.rollover.tip = None;
                return task;
            }
            RolloverMsg::Over(over) => {
                if let Some(tip) = self.rollover.tip.as_mut() {
                    tip.over = over;
                    if !over {
                        return Task::done(Message::Rollover(RolloverMsg::Left));
                    }
                }
            }
            RolloverMsg::Left => {
                let outside = self.rollover.tip.as_ref().is_some_and(|tip| tip.outside);
                if outside && !self.rollover_held() {
                    self.rollover.tip = None;
                }
            }
            RolloverMsg::Grab => {
                if let Some(tip) = self.rollover.tip.as_mut() {
                    tip.moved = tip.moved.or_else(|| tip.placed.get());
                    self.dock_ui.dock_drag = Some(crate::ui::dock::DockDrag::Rollover);
                    self.dock_ui.dock_drag_last = None;
                }
            }
            RolloverMsg::Close => {
                self.rollover.away = self.rollover.tip.as_ref().map(|tip| tip.target.place());
                return self.rollover_apply();
            }
            RolloverMsg::Nothing => {}
        }
        Task::none()
    }

    /// Run `edit` for the tooltip when the colour window was opened from it,
    /// else for the palette.
    pub(in crate::app) fn with_color_owner(
        &mut self,
        edit: impl FnOnce(&mut Self) -> Task<Message>,
    ) -> Task<Message> {
        if std::mem::take(&mut self.rollover.picks_color) {
            self.in_rollover(edit)
        } else {
            edit(self)
        }
    }

    /// The colour window opens for something else.
    pub(in crate::app) fn forget_rollover_color(&mut self) {
        self.rollover.picks_color = false;
    }

    /// The keyboard went to `focused`: when that is a field of the tooltip,
    /// say so there. Gives back what the palette is to know.
    pub(in crate::app) fn rollover_focus(
        &mut self,
        focused: Option<iced::widget::Id>,
    ) -> (Option<iced::widget::Id>, Task<Message>) {
        let Some(tip) = &self.rollover.tip else {
            return (focused, Task::none());
        };
        if self.rollover.running.is_some() {
            return (focused, Task::none());
        }
        let ours = focused
            .as_ref()
            .is_some_and(|id| tip.panel.prop_field_key_for_id(id).is_some());
        let (mine, other) = if ours {
            (focused, None)
        } else {
            (None, focused)
        };
        let task = self.in_rollover(|app| app.update_prop(PropMsg::SyncActive(mine)));
        (other, task)
    }

    /// Whether the tooltip shows its list of hatch patterns.
    pub(in crate::app) fn rollover_picks_pattern(&self) -> bool {
        self.rollover.tip.as_ref().is_some_and(|tip| tip.panel.hatch_pattern_picker_open)
    }

    /// Whether a tooltip is open.
    pub(in crate::app) fn rollover_open(&self) -> bool {
        self.rollover.tip.is_some()
    }

    /// Run `edit` with the tooltip's panel in the place of the palette's, on
    /// the object it is of.
    fn in_rollover(&mut self, edit: impl FnOnce(&mut Self) -> Task<Message>) -> Task<Message> {
        let i = self.active_tab;
        let Some(mut tip) = self.rollover.tip.take_if(|tip| tip.tab == self.tabs[i].id) else {
            return Task::none();
        };
        std::mem::swap(&mut *self.tabs[i].properties, &mut *tip.panel);
        self.rollover.running = Some(false);
        self.rollover.in_place = Some(tip.target);
        let target_before = std::mem::replace(&mut self.property_target_override, tip.object());
        self.seed_prop_focus(i, tip.object());
        let task = edit(self);
        self.property_target_override = target_before;
        self.rollover.in_place = None;
        let asked = self.rollover.running.take() == Some(true)
            || self.pointer_pulses.properties_refresh_pending == Some(i);
        // The edit may have opened another drawing.
        let Some(i) = self.tabs.iter().position(|tab| tab.id == tip.tab) else {
            return task;
        };
        std::mem::swap(&mut *self.tabs[i].properties, &mut *tip.panel);
        if asked {
            self.refresh_properties();
            let vertex = tip.panel.prop_vertex;
            match self.rollover_panel(i, tip.target, vertex) {
                Some(mut panel) => {
                    let old = &mut tip.panel;
                    panel.edit_buf = std::mem::take(&mut old.edit_buf);
                    panel.active_field = old.active_field.take();
                    panel.expanded_groups = std::mem::take(&mut old.expanded_groups);
                    panel.selected_row = old.selected_row.take();
                    panel.open_choice = old.open_choice;
                    *tip.panel = panel;
                }
                // The edit took the object away.
                None => return task,
            }
            tip.read = self.rollover_source(i);
        }
        self.seed_prop_focus(i, None);
        self.rollover.tip = Some(tip);
        // What a row sends later is the tooltip's too.
        task.map(|message| match message {
            Message::Prop(msg) => Message::Rollover(RolloverMsg::Row(msg)),
            message => message,
        })
    }

    /// Point the vertex and the table cells that edits go to at those of the
    /// panel in place: the tooltip's, of `object`, or the palette's.
    fn seed_prop_focus(&self, i: usize, object: Option<Handle>) {
        let panel = &self.tabs[i].properties;
        let cells = match object {
            Some(_) => None,
            None => self.picked_table_cells(i, &panel.source_handles),
        };
        let vertex = panel.prop_vertex;
        crate::entities::table::set_prop_cell_range(cells.map(|(range, _)| range));
        crate::scene::view::dispatch::set_prop_current_vertex(vertex);
        crate::entities::table::set_prop_current_cell(vertex);
        crate::entities::table::set_prop_current_cell_active(panel.prop_vertex_indicator_active);
    }

    /// The panel of `target`; `vertex` is the vertex or cell it shows.
    fn rollover_panel(&self, i: usize, target: Target, vertex: usize) -> Option<PropertiesPanel> {
        let scene = &self.tabs[i].scene;
        let doc = &scene.session.document;
        match target {
            Target::Selection(_) => {
                let palette = &self.tabs[i].properties;
                if palette.sections.is_empty() {
                    return None;
                }
                let mut panel = (**palette).clone();
                panel.close_popups();
                panel.edit_buf.clear();
                panel.active_field = None;
                panel.selected_row = None;
                // Its fields are not the palette's, though of the same objects.
                panel.in_tooltip = true;
                panel.field_key_by_id = crate::ui::properties::tooltip_field_key_map(&panel.sections);
                Some(panel)
            }
            Target::Part(handle, key) => {
                use crate::ui::cui::object_props::kind_title;
                crate::entities::common::set_unit_context(
                    crate::entities::common::UnitContext::from_header(&doc.header),
                );
                let found = scene.measure_part(handle, key);
                let kind = if found.faces > 0 {
                    "FACE"
                } else if found.vertices > 0 {
                    "VERTEX"
                } else {
                    "EDGE"
                };
                let title = kind_title(kind);
                Some(PropertiesPanel {
                    sections: vec![crate::scene::model::object::PropSection {
                        title: title.clone(),
                        props: self.part_rows(i, &found),
                    }],
                    title,
                    source_handles: vec![handle],
                    ..Default::default()
                })
            }
            Target::Object(handle) => self.object_panel(i, handle, vertex),
        }
    }

    /// The panel of one object that need not be selected.
    fn object_panel(&self, i: usize, handle: Handle, vertex: usize) -> Option<PropertiesPanel> {
        use crate::ui::dropdown_list::combo_box::State;
        let tab = &self.tabs[i];
        let doc = &tab.scene.session.document;
        let entity = doc.get_entity(handle)?;
        crate::entities::common::set_unit_context(
            crate::entities::common::UnitContext::from_header(&doc.header),
        );
        crate::entities::common::set_fixed_text_heights(doc);
        crate::entities::table::set_prop_cell_range(None);
        crate::scene::view::dispatch::set_prop_current_vertex(vertex);
        crate::entities::table::set_prop_current_cell(vertex);
        crate::entities::table::set_prop_current_cell_active(false);
        let text_styles: Vec<String> = doc
            .text_styles
            .iter()
            .map(|style| style.name.trim().to_string())
            .filter(|name| !name.is_empty())
            .collect();
        let scale = tab.scene.drawn_annotation_scale_handle(handle);
        let (mut sections, title) =
            self.entity_property_sections(i, handle, entity, &text_styles, scale, vertex);
        self.seed_prop_focus(i, None);
        let after_general = sections.len().min(1);
        sections.splice(
            after_general..after_general,
            self.property_set_sections(i, &[handle]),
        );
        let property_links = self.property_links(i, &[handle], &sections);
        if tab.scene.is_layer_locked(handle) || tab.scene.native_edit_disabled(handle) {
            super::properties::make_sections_read_only(&mut sections, &[]);
        }
        let layers = super::properties::property_layer_names_ordered(
            doc,
            tab.layers.layers.iter().map(|layer| layer.name.as_str()),
        );
        let linetypes = super::properties::property_linetype_items(doc);
        Some(PropertiesPanel {
            field_key_by_id: crate::ui::properties::tooltip_field_key_map(&sections),
            in_tooltip: true,
            sections,
            title,
            layer_combo: State::new(layers),
            linetype_combo: State::new(linetypes.clone()),
            lineweight_combo: State::new(crate::ui::properties::lw_options()),
            linetype_items: linetypes,
            property_links,
            source_handles: vec![handle],
            shown_layers: vec![entity.common().layer.clone()],
            prop_vertex: vertex,
            ..Default::default()
        })
    }

    /// What the tooltip shows of its panel.
    fn rollover_box(&self, i: usize, tip: &Tip) -> PropBox<'_> {
        // In the box it is solid, to read and to type in.
        let opacity = f32::from(self.prefs.rollover_opacity.clamp(10, 100)) / 100.0;
        let see_through = (opacity < 1.0 && !tip.over && !tip.busy())
            .then(|| crate::ui::style::chrome::see_through(&self.theme.active_theme, opacity));
        PropBox {
            see_through,
            ..self.rollover_rows(i, tip.target, &tip.panel)
        }
    }

    /// The rows the tooltip on `target` shows of `panel`.
    fn rollover_rows(&self, i: usize, target: Target, panel: &PropertiesPanel) -> PropBox<'_> {
        PropBox {
            general_only: matches!(target, Target::Selection(_))
                && self.prefs.rollover_selection_set == 1,
            block_parameters: self.prefs.rollover_params,
            ..self.property_box(i, panel, Which::Rollover)
        }
    }

    /// The fields Tab steps through in the panel in place: those on screen.
    pub(in crate::app) fn prop_tab_order(&self, i: usize) -> Vec<crate::ui::properties::FieldKey> {
        use crate::ui::dock::PanelId;
        let panel = &self.tabs[i].properties;
        if let Some(target) = self.rollover.in_place {
            return panel.box_tab_order(&self.rollover_rows(i, target, panel));
        }
        let docked = self.dock_panel_visible(PanelId::Properties)
            && self.dock_panel_on_screen(PanelId::Properties);
        match self.quick_box(i).filter(|_| !docked) {
            Some(shown) => panel.box_tab_order(&shown),
            None => panel.tab_order(),
        }
    }

    /// The tooltip over drawing `i`, in its place.
    pub(in crate::app) fn rollover_view(
        &self,
        i: usize,
        bottom_inset: f32,
    ) -> Option<iced::Element<'_, Message>> {
        use crate::app::view::overlay;
        let tip = self.rollover.tip.as_deref()?;
        if tip.tab != self.tabs[i].id {
            return None;
        }
        self.tabs[i].seed_by_layer_color_of(&tip.panel);
        let view = tip.panel.box_view(&self.rollover_box(i, tip))?;
        Some(match tip.moved {
            Some(at) => {
                overlay::position_canvas_overlay_clamped(at, bottom_inset, Vector::ZERO, view)
            }
            None => overlay::position_box_near_cursor(
                tip.anchor,
                bottom_inset,
                GAP,
                overlay::Side::default(),
                Some(tip.placed.clone()),
                None,
                view,
            ),
        })
    }
}

#[cfg(test)]
#[path = "rollover_tests.rs"]
mod tests;
