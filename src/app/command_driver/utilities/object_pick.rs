//! Object prompts answered from the command line: selection words, typed
//! windows, handles and points on objects.

use super::*;

impl OpenCADStudio {
    /// Standard selection keywords at a "Select objects:" prompt (#426):
    /// P / PREVIOUS re-selects the set the last command worked on, and
    /// L / LAST selects the most recently created object in the current
    /// space. Returns `Some` when the token was consumed as a keyword.
    /// Handled centrally so every gathering command gets them for free.
    pub(in crate::app) fn try_selection_keyword(&mut self, text: &str) -> Option<Task<Message>> {
        let i = self.active_tab;
        let gathering = self.tabs[i]
            .active_cmd
            .as_ref()
            .is_some_and(|c| c.selection_gathering().is_some_and(|cap| cap.is_selection_gathering()));
        if !gathering {
            return None;
        }
        let kw = text.trim().trim_start_matches('_').to_ascii_uppercase();
        let key = self.tabs[i].active_cmd.as_ref().map(|command| {
            &**command as *const dyn crate::command::CadCommand as *const () as usize
        });
        // The name Group asked for: its members join the set; an unknown
        // name asks again and Enter gives up on the group.
        if std::mem::take(&mut self.selection_ui.selection_group_pending) {
            return Some(self.pick_named_group(i, text));
        }
        // The name Named asked for: the members of that selection set that
        // are in this space join the set (or leave it in Remove mode); an
        // unknown name asks again and Enter gives up on the set.
        if std::mem::take(&mut self.selection_ui.selection_named_set_pending) {
            return Some(self.pick_named_set(i, text));
        }
        // What the step lists as an option of its own is that option: LAYMRG's
        // N is a layer Name, not a Named set.
        if self.step_names_own_option(i, text) {
            return None;
        }
        if let "G" | "GROUP" = kw.as_str() {
            self.selection_ui.selection_group_pending = true;
            self.command_line
                .push_info(crate::t!("Enter group name:").as_ref());
            return Some(Task::none());
        }
        if let "N" | "NAMED" = kw.as_str() {
            self.selection_ui.selection_named_set_pending = true;
            self.command_line
                .push_info(crate::t!("Enter selection set name:").as_ref());
            return Some(Task::none());
        }
        // SUbobject: picks take faces, edges and vertices of 3D objects
        // only; Object goes back to whole objects.
        if let "SU" | "SUBOBJECT" | "O" | "OBJECT" = kw.as_str() {
            self.selection_ui.selection_subobject = matches!(kw.as_str(), "SU" | "SUBOBJECT")
                .then_some(key)
                .flatten();
            self.show_prompt_again();
            return Some(Task::none());
        }
        // A bare number is a direct distance: the point that far from the
        // last point toward the cursor, picked like a typed point.
        if !kw.contains(',') {
            if let Some(typed) = self.distance_toward_cursor(i, &kw) {
                return self.typed_object_pick(&typed);
            }
        }

        // `?` lists the ways objects can be selected and asks again.
        if kw == "?" {
            self.command_line
                .push_error(crate::t!("*Invalid selection*").as_ref());
            self.command_line.push_info(
                crate::t!("Expects a point or Window/Last/Crossing/BOX/ALL/Fence/WPolygon/CPolygon/Group/Named/Add/Remove/Multiple/Previous/Undo/AUto/SIngle/SUbobject/Object")
                    .as_ref(),
            );
            if let Some(prompt) = self.tabs[i].active_cmd.as_ref().map(|c| c.prompt()) {
                self.command_line.push_info(&prompt);
            }
            return Some(Task::none());
        }
        // BOX / AUto / Multiple: a pick takes the object under it and a pick
        // in empty space opens a box whose direction decides window or
        // crossing, which is how picks already behave.
        if let "BOX" | "AU" | "AUTO" | "M" | "MULTIPLE" = kw.as_str() {
            self.tabs[i]
                .scene
                .selection
                .borrow_mut()
                .gesture
                .box_crossing_locked = false;
            if let Some(prompt) = self.tabs[i].active_cmd.as_ref().map(|c| c.prompt()) {
                self.command_line.push_info(&prompt);
            }
            return Some(Task::none());
        }
        // Undo takes back the selection steps of this prompt, newest first.
        if let "U" | "UNDO" = kw.as_str() {
            return Some(self.undo_selection_step(i, key));
        }

        // Modes that arm the next gesture rather than selecting anything now.
        // Dragging normally decides window-vs-crossing from the direction the
        // corner travels; asking for one by name has to override that, and hold
        // the override until the box is finished. (#596)
        if let "W" | "WINDOW" | "C" | "CROSSING" = kw.as_str() {
            let crossing = matches!(kw.as_str(), "C" | "CROSSING");
            {
                let mut selection = self.tabs[i].scene.selection.borrow_mut();
                selection.gesture.box_crossing = crossing;
                selection.gesture.box_crossing_locked = true;
            }
            let hint = if crossing {
                crate::t!("Crossing: specify first corner.")
            } else {
                crate::t!("Window: specify first corner.")
            };
            self.command_line.push_info(hint.as_ref());
            return Some(Task::none());
        }

        // Whether a pick adds to the set or takes away from it, for the rest of
        // this selection. Mirrors PICKADD, which the pick paths already read.
        // The step's prompt turns to "Remove objects:" and back (the
        // per-message prompt mirror shows it); no separate mode line.
        if let "R" | "REMOVE" | "A" | "ADD" = kw.as_str() {
            self.selection_ui.select_remove_mode = !matches!(kw.as_str(), "A" | "ADD");
            crate::modules::draw::select::set_remove_mode(self.selection_ui.select_remove_mode);
            return Some(Task::none());
        }

        let add = self.resolve_selection_keyword_handles(i, &kw)?;
        if add.is_empty() {
            self.command_line.push_info(
                crate::t!(match kw.as_str() {
                    "P" | "PREVIOUS" => "No previous selection set.",
                    "ALL" => "Nothing to select.",
                    _ => "No last object.",
                })
                .as_ref(),
            );
            return Some(Task::none());
        }
        // ALL and Previous report a count without groups; Last takes the
        // last object's whole group and counts it, as a pick does.
        self.selection_ui.selection_group_named = !matches!(kw.as_str(), "L" | "LAST");
        Some(self.pick_objects(i, add))
    }

    /// The prompt of the step again, after a word that only changed how the
    /// next pick works.
    fn show_prompt_again(&mut self) {
        if let Some(prompt) = self.tabs[self.active_tab]
            .active_cmd
            .as_ref()
            .map(|c| c.prompt())
        {
            self.command_line.push_info(&prompt);
        }
    }

    /// Put `add` into the set, or in Remove mode take it out, and hand the set
    /// to the command.
    fn pick_objects(&mut self, i: usize, add: Vec<Handle>) -> Task<Message> {
        let remove = self.selection_ui.select_remove_mode;
        self.point_input.last_pick = Some((add.clone(), remove));
        for h in add {
            if remove {
                self.tabs[i].scene.deselect_entity(h);
            } else {
                self.tabs[i].scene.select_entity(h, false);
            }
        }
        self.refresh_properties();
        let handles: Vec<Handle> = self.tabs[i]
            .scene
            .selected_entities()
            .into_iter()
            .map(|(h, _)| h)
            .collect();
        self.feed_command(StepInput::SelectionComplete(handles))
    }

    /// The answer to "Enter group name:".
    fn pick_named_group(&mut self, i: usize, text: &str) -> Task<Message> {
        let name = text.trim();
        if name.is_empty() {
            let found = 0;
            self.command_line
                .push_info(crate::tf!("{found} found").as_ref());
            self.show_prompt_again();
            return Task::none();
        }
        let members: Option<Vec<Handle>> = self.tabs[i]
            .scene
            .session.groups()
            .find(|group| group.name.eq_ignore_ascii_case(name))
            .map(|group| {
                group
                    .entities
                    .iter()
                    .copied()
                    .filter(|h| self.tabs[i].scene.session.document.get_entity(*h).is_some())
                    .collect()
            });
        let Some(add) = members else {
            self.command_line
                .push_error(crate::t!("Invalid group name.").as_ref());
            self.command_line
                .push_info(crate::t!("Enter group name:").as_ref());
            self.selection_ui.selection_group_pending = true;
            return Task::none();
        };
        self.selection_ui.selection_group_named = true;
        self.pick_objects(i, add)
    }

    /// The answer to "Enter selection set name:".
    fn pick_named_set(&mut self, i: usize, text: &str) -> Task<Message> {
        let name = text.trim();
        if name.is_empty() {
            let found = 0;
            self.command_line
                .push_info(crate::tf!("{found} found").as_ref());
            self.show_prompt_again();
            return Task::none();
        }
        let Some(recall) = self.tabs[i].scene.named_selection_recall(name) else {
            self.command_line
                .push_error(crate::t!("Invalid selection set name.").as_ref());
            self.command_line
                .push_info(crate::t!("Enter selection set name:").as_ref());
            self.selection_ui.selection_named_set_pending = true;
            return Task::none();
        };
        self.report_named_selection_left_out(&recall);
        let add = recall.selectable;
        self.selection_ui.selection_group_named = true;
        self.pick_objects(i, add)
    }

    /// Take back the newest selection step of the prompt of command `key`.
    fn undo_selection_step(&mut self, i: usize, key: Option<usize>) -> Task<Message> {
        let step = (Some(self.selection_ui.selection_undo.0) == key)
            .then(|| self.selection_ui.selection_undo.1.pop())
            .flatten();
        let Some((handles, removed)) = step else {
            self.command_line
                .push_info(crate::t!("All selections have been undone.").as_ref());
            if let Some(prompt) = self.tabs[i].active_cmd.as_ref().map(|c| c.prompt()) {
                self.command_line.push_info(&prompt);
            }
            return Task::none();
        };
        for handle in handles {
            if removed {
                self.tabs[i].scene.select_entity(handle, false);
            } else {
                self.tabs[i].scene.deselect_entity(handle);
            }
        }
        self.selection_ui.select_remove_mode = false;
        crate::modules::draw::select::set_remove_mode(false);
        self.refresh_properties();
        self.selection_ui.selection_undoing = true;
        let handles: Vec<Handle> = self.tabs[i]
            .scene
            .selected_entities()
            .into_iter()
            .map(|(h, _)| h)
            .collect();
        self.feed_command(StepInput::SelectionComplete(handles))
    }

    /// The point a bare number names: that far from the last point toward the
    /// cursor, as typed coordinates.
    fn distance_toward_cursor(&self, i: usize, number: &str) -> Option<String> {
        let distance = number.parse::<f64>().ok()?;
        let anchor = self.point_input.last_point.or_else(|| self.last_entered_point(i))?;
        let toward = self.tabs[i].last_cursor_world - anchor;
        let toward = glam::DVec3::new(toward.x, toward.y, 0.0);
        if !distance.is_finite() {
            return None;
        }
        // With the cursor on the last point the distance has no
        // direction: the pick is the last point itself.
        let on_anchor = toward.length() <= 1e-6 * (1.0 + anchor.length());
        let world = if on_anchor {
            anchor
        } else {
            anchor + toward.normalize() * distance
        };
        let typed = self.tabs[i].ucs_xform().to_ucs(world);
        Some(format!("{},{},{}", typed.x, typed.y, typed.z))
    }

    /// Resolve `ALL`, `L`/`LAST`, or `P`/`PREVIOUS` in tab `i`. Returns `None`
    /// for any other token.
    pub(in crate::app) fn resolve_selection_keyword_handles(
        &self,
        i: usize,
        kw: &str,
    ) -> Option<Vec<Handle>> {
        // The selectable objects of the current space: those drawn with wires,
        // and fills (hatches have no wire of their own). On a layout the wires
        // include the model seen through its viewports, which is not on the
        // sheet, so every object is checked for its owner.
        let space_objects = || -> Vec<Handle> {
            let scene = &self.tabs[i].scene;
            let space = scene.interaction_block_handle();
            let in_space = |h: &Handle| {
                scene.session.document.get_entity(*h).is_some_and(|e| {
                    let owner = e.common().owner_handle;
                    owner == space || owner.is_null()
                })
            };
            let mut seen = std::collections::HashSet::new();
            scene
                .entity_wires()
                .iter()
                .filter_map(|w| crate::scene::Scene::handle_from_wire_name(&w.name))
                .chain(scene.models.hatches.keys().copied())
                .filter(|h| seen.insert(*h) && in_space(h))
                .collect()
        };
        match kw.trim().trim_start_matches('_').to_ascii_uppercase().as_str() {
            // Every selectable object of the current space.
            "ALL" => Some(space_objects()),
            "P" | "PREVIOUS" => Some(
                self.tabs[i]
                    .prev_selection
                    .iter()
                    .copied()
                    .filter(|&h| self.tabs[i].scene.session.document.get_entity(h).is_some())
                    .collect(),
            ),
            // Highest handle among the selectable wires of the current space —
            // handles are handed out monotonically, so that is the most
            // recently created object.
            "L" | "LAST" => Some(
                space_objects()
                    .into_iter()
                    .max_by_key(|h| h.value())
                    .into_iter()
                    .collect(),
            ),
            _ => None,
        }
    }

    /// The prompt a box clicked in empty space shows while it waits for its
    /// opposite corner: the corner, or a Fence / WPolygon / CPolygon that
    /// starts from the clicked point.
    pub(in crate::app) fn push_box_corner_prompt(&mut self) {
        self.command_line
            .push_info(&crate::command::box_corner_prompt());
    }

    /// Whether a clicked box waits for its opposite corner where a Fence,
    /// WPolygon or CPolygon may still take its place: with no command
    /// running, or in the generic object gathering. A box opened by a typed
    /// corner offers none, and a command with a Fence of its own (TRIM) reads
    /// the word itself.
    pub(in crate::app) fn box_corner_prompt_pending(&self) -> bool {
        if self.point_input.typed_window_corner.is_some() {
            return false;
        }
        let tab = &self.tabs[self.active_tab];
        let open = {
            let selection = tab.scene.selection.borrow();
            let gesture = &selection.gesture;
            gesture.box_anchor.is_some()
                && gesture.box_anchor_world.is_some()
                && !gesture.poly_active
        };
        open && match tab.active_cmd.as_ref() {
            None => true,
            Some(command) => command.name() == "SELECT" && command.selection_gathering().is_some_and(|cap| cap.is_selection_gathering()),
        }
    }

    /// The prompt and the options of that box, for the command line to pin
    /// and to show as it does a command step's: the three paths as buttons,
    /// their shortcuts marked.
    pub(in crate::app) fn box_corner_step(
        &self,
    ) -> Option<(String, Vec<crate::command::CmdOption>)> {
        self.box_corner_prompt_pending().then(|| {
            (
                crate::command::box_corner_prompt(),
                crate::command::box_corner_options(),
            )
        })
    }

    /// Fence / WPolygon / CPolygon typed while a clicked box waits for its
    /// opposite corner: the box goes and the path starts at the clicked
    /// point, the next clicks adding its vertices and Enter applying it, as
    /// the reference does. With no command running the path is picked by a
    /// SELECT that ends with it, so the objects stay selected as a box would
    /// leave them. `None` when no clicked box is open or the token is none of
    /// the three; a box opened by a typed corner refuses them, as the
    /// reference does.
    pub(in crate::app) fn try_box_path_keyword(&mut self) -> Option<Task<Message>> {
        use crate::modules::draw::select::{SelectObjectsCommand, IMPLIED_PATH_DONE};
        let i = self.active_tab;
        let word = self
            .command_line
            .input
            .trim()
            .trim_start_matches('_')
            .to_ascii_uppercase();
        if !matches!(
            word.as_str(),
            "F" | "FENCE" | "WP" | "WPOLYGON" | "CP" | "CPOLYGON"
        ) || !self.box_corner_prompt_pending()
        {
            return None;
        }
        let anchor = self.tabs[i]
            .scene
            .selection
            .borrow()
            .gesture
            .box_anchor_world?;
        let implied = self.tabs[i].active_cmd.is_none();
        let mut command: Box<dyn crate::command::CadCommand> = match self.tabs[i].active_cmd.take()
        {
            Some(command) => command,
            None => Box::new(SelectObjectsCommand::routed("SELECT", IMPLIED_PATH_DONE)),
        };
        let started = command.on_text_input(&word).is_some() && !command.selection_gathering().is_some_and(|cap| cap.is_selection_gathering());
        if !started {
            if !implied {
                self.tabs[i].active_cmd = Some(command);
            }
            return None;
        }
        let _ = command.on_point(anchor);
        self.tabs[i].active_cmd = Some(command);
        self.tabs[i]
            .scene
            .selection
            .borrow_mut()
            .gesture
            .clear_left();
        self.point_input.last_point = Some(anchor);
        self.command_line.input.clear();
        self.command_line.answer_last_prompt(&word);
        if let Some(prompt) = self.tabs[i].active_cmd.as_ref().map(|c| c.prompt()) {
            self.command_line.push_info(&prompt);
        }
        Some(Task::none())
    }

    /// A typed coordinate in world space: relative to the last point when it
    /// starts with `@`, through the active UCS otherwise.
    fn typed_wcs(&self, i: usize, token: &str) -> Option<glam::DVec3> {
        let (coord, kind) = crate::app::helpers::parse_coord(token)?;
        let ucs = &self.tabs[i].active_ucs.clone().filter(|_| !kind.is_world());
        Some(
            match (kind.is_relative(), self.relative_input_base(i)) {
                (true, Some(base)) => {
                    base + match ucs {
                        Some(value) => crate::app::helpers::ucs_rotate_vec(coord, value),
                        None => coord,
                    }
                }
                _ => match ucs {
                    Some(value) => crate::app::helpers::ucs_to_wcs(coord, value),
                    None => coord,
                },
            },
        )
    }

    /// Window or Crossing was asked for by name at the running "Select
    /// objects" prompt and its first corner is still to come.
    pub(in crate::app) fn awaits_box_corner(&self, i: usize) -> bool {
        let gesture = &self.tabs[i].scene.selection.borrow().gesture;
        gesture.box_crossing_locked
            && gesture.box_anchor.is_none()
            && self.tabs[i].active_cmd.as_ref().is_some_and(|command| {
                command.selection_gathering().is_some_and(|cap| cap.is_selection_gathering())
            })
    }

    /// A typed first corner draws its box out to the cursor, as a clicked
    /// one does; a click then finishes it through the same machinery.
    fn open_typed_window_box(&mut self, i: usize, corner: glam::DVec3) {
        let (vw, vh) = {
            let mut selection = self.tabs[i].scene.selection.borrow_mut();
            selection.gesture.box_anchor_world = Some(corner);
            selection.view.vp_size
        };
        self.reproject_box_anchor(i, vw, vh);
        let mut selection = self.tabs[i].scene.selection.borrow_mut();
        let Some(anchor) = selection.gesture.box_anchor else {
            return;
        };
        let current = selection.input.last_move_pos.unwrap_or(anchor);
        selection.gesture.box_current = Some(current);
        if !selection.gesture.box_crossing_locked {
            selection.gesture.box_crossing = crate::scene::selection_box_crossing(anchor, current);
        }
    }

    /// Drops the box a typed corner opened, if it is still that one.
    pub(in crate::app) fn close_typed_window_box(&mut self, i: usize, corner: glam::DVec3) {
        let mut selection = self.tabs[i].scene.selection.borrow_mut();
        if selection.gesture.box_anchor_world == Some(corner) {
            selection.gesture.box_anchor = None;
            selection.gesture.box_anchor_world = None;
            selection.gesture.box_current = None;
        }
    }

    /// A typed coordinate at an object prompt picks the object under it, as
    /// a click there would: while objects are gathered it adds the object
    /// found there (or, on empty space, starts a window whose opposite
    /// corner is the next typed coordinate), and at a single-object prompt
    /// that takes no points it is the pick itself. `None` when the token is
    /// no coordinate or the prompt reads it some other way. Shared by the
    /// command line and the token feeder so both read a typed point the same.
    /// SUbobject mode of the running gathering prompt.
    pub(in crate::app) fn subobject_mode(&self) -> bool {
        let i = self.active_tab;
        self.tabs[i].active_cmd.as_ref().is_some_and(|command| {
            command.selection_gathering().is_some_and(|cap| cap.is_selection_gathering())
                && self.selection_ui.selection_subobject
                    == Some(
                        &**command as *const dyn crate::command::CadCommand as *const () as usize,
                    )
        })
    }

    /// A segment of polyline `handle` just picked as a sub-object (`None`:
    /// an object without sub-objects, so nothing): report it and hand the
    /// selection to the prompt.
    pub(in crate::app) fn feed_subobject_pick(&mut self, handle: Option<Handle>) -> Task<Message> {
        let i = self.active_tab;
        self.point_input.last_pick = Some((handle.into_iter().collect(), false));
        self.refresh_properties();
        let handles: Vec<Handle> = self.tabs[i]
            .scene
            .selected_entities()
            .into_iter()
            .map(|(h, _)| h)
            .collect();
        self.feed_command(StepInput::SelectionComplete(handles))
    }

    /// Says that the object prompt has no use for a token, as the command
    /// line does, and leaves the prompt open.
    fn refuse_object_token(&mut self, i: usize) -> Task<Message> {
        if let Some(command) = self.tabs[i].active_cmd.as_deref() {
            let line = crate::command::point_rejection_line(command);
            self.command_line.push_rejection(&line);
        }
        Task::none()
    }

    /// Whether the active step lists `token` among its own options.
    fn step_names_option(&self, i: usize, token: &str) -> bool {
        let word = token.trim().trim_start_matches('_');
        self.tabs[i].active_cmd.as_ref().is_some_and(|command| {
            command.options().iter().any(|option| {
                !option.keyword.is_empty()
                    && (option.keyword.eq_ignore_ascii_case(word)
                        || option.label.eq_ignore_ascii_case(word))
            })
        })
    }

    /// Like [`Self::step_names_option`], without the selection words a
    /// "Select objects:" step lists as buttons (Window, ALL, Last, ...).
    fn step_names_own_option(&self, i: usize, token: &str) -> bool {
        const SELECTION: [(&str, &str); 11] = [
            ("Window", "W"),
            ("Crossing", "C"),
            ("Fence", "F"),
            ("WPolygon", "WP"),
            ("CPolygon", "CP"),
            ("Box", "BOX"),
            ("All", "ALL"),
            ("Add", "A"),
            ("Remove", "R"),
            ("Previous", "P"),
            ("Last", "L"),
        ];
        let word = token.trim().trim_start_matches('_');
        self.tabs[i].active_cmd.as_ref().is_some_and(|command| {
            command.options().iter().any(|option| {
                !option.keyword.is_empty()
                    && (option.keyword.eq_ignore_ascii_case(word)
                        || option.label.eq_ignore_ascii_case(word))
                    && !SELECTION.iter().any(|(label, keyword)| {
                        option.keyword == *keyword && option.label == crate::t!(label).as_ref()
                    })
            })
        })
    }

    /// Whether `text` is a coordinate at a prompt that takes an object, or
    /// gathers objects, and no point: it names the object there (or a corner
    /// of the selection window), and the step's text reader has no use for it.
    pub(in crate::app) fn coordinate_names_object(&self, i: usize, text: &str) -> bool {
        crate::app::helpers::parse_coord(text).is_some()
            && self.tabs[i].active_cmd.as_ref().is_some_and(|command| {
                (command.needs_entity_pick()
                    || command
                        .selection_gathering()
                        .is_some_and(|cap| cap.is_selection_gathering()))
                    && command
                        .entity_pick_options()
                        .is_none_or(|c| c.typed_point_picks_entity() && !c.entity_pick_accepts_points())
            })
    }

    /// Add the picked object to the set a selection prompt gathers, or take it
    /// out in Remove mode.
    fn gather_picked_object(&mut self, i: usize, handle: Handle) -> Task<Message> {
        self.point_input.last_pick = Some((vec![handle], self.selection_ui.select_remove_mode));
        if self.selection_ui.select_remove_mode {
            self.tabs[i].scene.deselect_entity(handle);
        } else {
            self.tabs[i].scene.select_entity(handle, false);
        }
        self.refresh_properties();
        let handles: Vec<Handle> = self.tabs[i]
            .scene
            .selected_entities()
            .into_iter()
            .map(|(h, _)| h)
            .collect();
        self.feed_command(StepInput::SelectionComplete(handles))
    }

    /// An object named by its handle: a pick at a prompt for one object, and
    /// one more object of the set at a prompt that gathers a selection.
    pub(in crate::app) fn feed_picked_object(&mut self, handle: Handle, point: glam::DVec3) -> Task<Message> {
        let i = self.active_tab;
        let gathers = self.tabs[i].active_cmd.as_ref().is_some_and(|command| {
            !command.needs_entity_pick()
                && command.selection_gathering().is_some_and(|cap| cap.is_selection_gathering())
        });
        if gathers {
            self.gather_picked_object(i, handle)
        } else {
            self.feed_command(StepInput::EntityPick(handle, point))
        }
    }

    pub(in crate::app) fn typed_object_pick(&mut self, token: &str) -> Option<Task<Message>> {
        let i = self.active_tab;
        let (gathering, picks_entity, key, keep) = self.tabs[i].active_cmd.as_ref().map(|command| {
            (
                command.selection_gathering().is_some_and(|cap| cap.is_selection_gathering()),
                command.needs_entity_pick()
                    && command.entity_pick_options().is_none_or(|c| c.typed_point_picks_entity()),
                &**command as *const dyn crate::command::CadCommand as *const () as usize,
                command.selection_options().and_then(|c| c.selection_entity_filter()),
            )
        })?;
        if let Some(task) = self.close_typed_window(i, token, gathering.then_some(key)) {
            return Some(task);
        }
        if !gathering && !picks_entity {
            return None;
        }
        let last = picks_entity
            && matches!(token.trim().to_ascii_uppercase().as_str(), "L" | "LAST")
            && self.tabs[i]
                .active_cmd
                .as_ref()
                .is_some_and(|command| command.entity_pick_options().is_some_and(|c| c.entity_pick_accepts_last()));
        if last {
            // The object the selection's Last finds, hatches included.
            let handle = self
                .resolve_selection_keyword_handles(i, "L")
                .and_then(|found| found.first().copied())
                .unwrap_or(Handle::NULL);
            self.push_ucs_to_cmd(i);
            return Some(self.feed_command(StepInput::EntityPick(handle, glam::DVec3::ZERO)));
        }
        let wcs = self.typed_wcs(i, token)?;
        let owner = self.tabs[i].edited_space();
        // A typed point off the screen finds nothing, as a click there could
        // not: the object prompt then reads it as empty space.
        // It finds what a click there would: an object within the pick box
        // (measured: a point 6 pixels off a line picks it, 7.5 does not, at
        // PICKBOX 5).
        let (_, pixels) = self.tabs[i].scene.selection.borrow().view.vp_size;
        let tolerance = (pixels > 0.0).then(|| {
            let per_px = self.tabs[i].scene.view_state.camera.borrow().ortho_size() as f64 * 2.0 / f64::from(pixels);
            f64::from(crate::ui::overlay::pick_box_aperture_px(self.prefs.pick_box)) * per_px
        });
        let upright = self.tabs[i].ucs_xform().axes().3.z.abs() < 1.0 - 1.0e-9;
        // After Window or Crossing the point is the first corner of the box,
        // whatever lies under it.
        let found = (!self.awaits_box_corner(i) && self.typed_point_in_view(i, wcs))
            .then(|| {
                entity_at_typed_point(&self.tabs[i].scene.session.document, owner, wcs, keep, tolerance, upright)
                    .or_else(|| drawn_object_at_typed_point(&self.tabs[i].scene, owner, wcs, keep, tolerance))
            })
            .flatten();
        // A prompt for a face: a point on a solid's face finds the solid, as a
        // click on that face does.
        use crate::scene::sub_select::PartPick;
        let part = self.tabs[i]
            .active_cmd
            .as_ref()
            .filter(|_| !gathering)
            .and_then(|command| command.entity_pick_options()?.entity_pick_part());
        let found = match (found, part) {
            (None, Some(PartPick::Face | PartPick::EdgeOrFace)) if self.typed_point_in_view(i, wcs) => {
                self.body_with_face_at(i, owner, wcs, tolerance)
            }
            (found, _) => found,
        };
        if found.is_none() && matches!(part, Some(PartPick::Face | PartPick::Edge | PartPick::EdgeOrFace)) {
            self.command_line
                .push_error(crate::t!("Nothing found at that point.").as_ref());
            return Some(Task::none());
        }
        if gathering {
            return Some(self.gather_at_typed_point(i, key, found, wcs, tolerance));
        }
        if !self.command_point_allowed(i, wcs) {
            return Some(Task::none());
        }
        self.point_input.last_point = Some(wcs);
        self.push_ucs_to_cmd(i);
        // A fill has no line of its own: it is found where a click would
        // find it, when the prompt takes fills.
        let found = found.or_else(|| {
            let takes_fills = self.tabs[i]
                .active_cmd
                .as_ref()
                .is_some_and(|c| c.entity_pick_options().is_some_and(|c| c.entity_pick_includes_fills()));
            (takes_fills && self.typed_point_in_view(i, wcs))
                .then(|| self.tabs[i].scene.fill_at_point_xy(owner, wcs.truncate(), tolerance.unwrap_or(1.0e-6)))
                .flatten()
        });
        Some(self.feed_command(StepInput::EntityPick(found.unwrap_or(Handle::NULL), wcs)))
    }

    /// The opposite corner of the window a typed corner opened. `None` when no
    /// such window waits for command `gathering`, which gathers objects.
    fn close_typed_window(
        &mut self,
        i: usize,
        token: &str,
        gathering: Option<usize>,
    ) -> Option<Task<Message>> {
        if let Some((pending, first)) = self.point_input.typed_window_corner.take() {
            // The box a typed corner opened may already be gone: a click
            // finished it, or Esc dropped it.
            let still_open = self.tabs[i]
                .scene
                .selection
                .borrow()
                .gesture
                .box_anchor_world
                == Some(first);
            if gathering == Some(pending) && still_open {
                let Some(second) = self.typed_wcs(i, token) else {
                    // Enter or a word where the opposite corner belongs: the
                    // selection prompt comes back with the corner still open.
                    self.point_input.typed_window_corner = Some((pending, first));
                    self.command_line
                        .push_error(crate::t!("Invalid window specification.").as_ref());
                    if let Some(prompt) = self.tabs[i].active_cmd.as_ref().map(|c| c.prompt()) {
                        self.command_line.push_info(&prompt);
                    }
                    self.command_line
                        .push_info(crate::t!("Specify opposite corner:").as_ref());
                    return Some(Task::none());
                };
                self.point_input.last_point = Some(second);
                self.close_typed_window_box(i, first);
                return Some(self.select_typed_window(first, second));
            }
        }
        None
    }

    /// Add what is at typed point `wcs` to the set command `key` gathers; at an
    /// empty place the point opens a window.
    fn gather_at_typed_point(
        &mut self,
        i: usize,
        key: usize,
        found: Option<Handle>,
        wcs: glam::DVec3,
        tolerance: Option<f64>,
    ) -> Task<Message> {
        self.point_input.last_point = Some(wcs);
        // In SUbobject mode a polyline gives the segment under the
        // point; an object with no sub-objects of its own to pick is
        // passed over: nothing is found.
        if let Some(handle) = found.filter(|_| self.selection_ui.selection_subobject == Some(key)) {
            // Seen in plan, as the point was typed; a body at the point.
            let pick = crate::scene::sub_select::SubPick {
                to_screen: &|p: glam::DVec3| [p.x, p.y],
                at: [wcs.x, wcs.y],
                reach: tolerance.unwrap_or(0.0),
                modes: self.prefs.sub_modes(),
            };
            let scene = &mut self.tabs[i].scene;
            if let Some(key) = scene.sub_part_at(handle, &pick, Some(wcs)) {
                scene.toggle_sub(handle, key, wcs);
                return self.feed_subobject_pick(Some(handle));
            }
        }
        let found = match found {
            Some(handle)
                if self.selection_ui.selection_subobject == Some(key)
                    && !matches!(
                        self.tabs[i].scene.session.document.get_entity(handle),
                        Some(
                            document::EntityType::Solid3D(_)
                                | document::EntityType::Region(_)
                                | document::EntityType::Body(_)
                                | document::EntityType::Surface(_)
                                | document::EntityType::Mesh(_)
                        )
                    ) =>
            {
                self.point_input.last_pick = Some((Vec::new(), false));
                let handles: Vec<Handle> = self.tabs[i]
                    .scene
                    .selected_entities()
                    .into_iter()
                    .map(|(h, _)| h)
                    .collect();
                return self.feed_command(StepInput::SelectionComplete(handles));
            }
            other => other,
        };
        let Some(handle) = found else {
            self.point_input.typed_window_corner = Some((key, wcs));
            self.open_typed_window_box(i, wcs);
            self.command_line
                .push_info(crate::t!("Specify opposite corner:").as_ref());
            return Task::none();
        };
        self.gather_picked_object(i, handle)
    }

    /// The solid or surface of `owner` with a face within `reach` of `point`, the nearest
    /// one if several.
    fn body_with_face_at(
        &mut self,
        i: usize,
        owner: Handle,
        point: glam::DVec3,
        reach: Option<f64>,
    ) -> Option<Handle> {
        let reach = reach.unwrap_or(1.0e-6);
        let scene = &self.tabs[i].scene;
        let bodies: Vec<Handle> = scene
            .session
            .document
            .entities()
            .filter(|entity| {
                matches!(entity, document::EntityType::Solid3D(_) | document::EntityType::Surface(_))
                    && entity.common().owner_handle == owner
                    && scene.entity_pickable(entity.common().handle)
            })
            .map(|entity| entity.common().handle)
            .collect();
        bodies
            .into_iter()
            .filter_map(|handle| {
                let body = self.surfacing_body(i, handle)?;
                let faces: Vec<u32> = (0..body.faces.len() as u32).collect();
                let (_, distance) = ocs_solid::model::nearest_face(&body, &faces, point.to_array())?;
                (distance <= reach).then_some((distance, handle))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, handle)| handle)
    }

    /// A handle typed (or sent by LISP as `0x…`) at a selection prompt adds
    /// that object to the set, as a click on it would; fed as an object pick
    /// it ended the command instead. `None` when the command is not
    /// gathering a selection or the handle names no object.
    fn select_typed_handle(&mut self, i: usize, handle: Handle) -> Option<Task<Message>> {
        let gathering = self.tabs[i].active_cmd.as_ref().is_some_and(|command| {
            command
                .selection_gathering()
                .is_some_and(|cap| cap.is_selection_gathering())
        });
        if !gathering || self.tabs[i].scene.session.document.get_entity(handle).is_none() {
            return None;
        }
        self.point_input.last_pick = Some((vec![handle], self.selection_ui.select_remove_mode));
        if self.selection_ui.select_remove_mode {
            self.tabs[i].scene.deselect_entity(handle);
        } else {
            self.tabs[i].scene.select_entity(handle, false);
        }
        self.refresh_properties();
        let handles: Vec<Handle> = self.tabs[i]
            .scene
            .selected_entities()
            .into_iter()
            .map(|(h, _)| h)
            .collect();
        Some(self.feed_command(StepInput::SelectionComplete(handles)))
    }

    /// Feed one word to a step that asks for objects: a handle, a selection
    /// word, an option of the step or a point on an object.
    pub(super) fn feed_object_token(&mut self, i: usize, token: &str) -> Task<Message> {
        // Explicit `0x<HEX>` handles (emitted by LISP `(command ...)` for
        // enames and selection-set members) unambiguously refer to an entity
        // and must bypass typed-coordinate / window-box / keyword parsing.
        let trimmed = token.trim();
        if let Some(hex) = trimmed.strip_prefix("0x").or_else(|| trimmed.strip_prefix("0X")) {
            if !hex.is_empty() {
                if let Ok(v) = u64::from_str_radix(hex, 16) {
                    let handle = Handle::new(v);
                    if let Some(task) = self.select_typed_handle(i, handle) {
                        return task;
                    }
                    return self.pick_at_middle(i, handle);
                }
            }
        }
        // What the step does not name as an option of its own is a
        // selection word or a point on an object first, as on the command
        // line: a step whose reader takes every word would swallow it.
        // A step that asks for a name keeps the word: a layer may be called
        // "B" or "All".
        let free_text = self.tabs[i]
            .active_cmd
            .as_ref()
            .is_some_and(|command| command.input_kind() == crate::command::InputKind::FreeText);
        if !free_text && !self.step_names_option(i, token) {
            if let Some(task) = self.try_selection_keyword(token) {
                return task;
            }
            if self.coordinate_names_object(i, token) {
                if let Some(task) = self.typed_object_pick(token) {
                    return task;
                }
            }
        }
        // Option keywords take precedence over the handle reading —
        // "F"/"C"/"E" are valid hex, but during TRIM/EXTEND they are the
        // Fence/Crossing/Edge options (#336). Only an unconsumed token
        // falls through to the handle interpretation.
        let consumed = self.tabs[i].active_cmd.as_mut().and_then(|c| {
            let norm = normalize_global_option_keyword(c.as_ref(), token);
            c.on_text_input(norm.as_deref().unwrap_or(token))
        });
        if let Some(r) = consumed {
            return self.apply_cmd_result(r);
        }
        if let Some(task) = self.try_selection_keyword(token) {
            return task;
        }
        if let Some(task) = self.typed_object_pick(token) {
            return task;
        }
        let accepts_points = self.tabs[i]
            .active_cmd
            .as_ref()
            .is_some_and(|command| command.entity_pick_options().is_some_and(|c| c.entity_pick_accepts_points()));
        if accepts_points {
            if let Some(wcs) = self.typed_wcs(i, token) {
                if self.command_point_allowed(i, wcs) {
                    self.point_input.last_point = Some(wcs);
                    self.push_ucs_to_cmd(i);
                    return self.feed_command(StepInput::Point(wcs));
                }
                return Task::none();
            }
        }
        if let Ok(v) = u64::from_str_radix(token.trim_start_matches("0x"), 16) {
            let handle = Handle::new(v);
            if let Some(task) = self.select_typed_handle(i, handle) {
                return task;
            }
            if self.tabs[i].scene.session.document.get_entity(handle).is_none() {
                // "A" reads as a handle too: no object has it, so it is
                // a word this step does not know.
                return self.refuse_object_token(i);
            }
            return self.pick_at_middle(i, handle);
        }
        self.refuse_object_token(i)
    }

    /// Pick object `handle` at the middle of its box.
    fn pick_at_middle(&mut self, i: usize, handle: Handle) -> Task<Message> {
        let pt = self.tabs[i]
            .scene
            .session.document
            .get_entity(handle)
            .map(|e| {
                let bb = e.as_entity().bounding_box();
                glam::Vec3::new(
                    ((bb.min.x + bb.max.x) * 0.5) as f32,
                    ((bb.min.y + bb.max.y) * 0.5) as f32,
                    0.0,
                )
            })
            .unwrap_or(glam::Vec3::ZERO);
        self.feed_command(StepInput::EntityPick(handle, pt.as_dvec3()))
    }
}
