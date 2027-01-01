//! What follows a handled message: prompts, palettes and ribbon tabs are
//! brought up to date with the drawing.

use super::*;

/// Records a slow message.
pub(super) fn record_update_time(
    started: Instant,
    label: &str,
    other_variant: Option<&str>,
    dispatch_ms: f64,
) {
    let elapsed_us = started.elapsed().as_micros() as u64;
    crate::perf::note_update_time(elapsed_us);
    let elapsed_ms = elapsed_us as f64 / 1000.0;
    if elapsed_ms >= 5.0 {
        let variant = other_variant
            .map(|variant| format!(" variant={variant}"))
            .unwrap_or_default();
        let line = format!(
            "[perf] update {:>7.1}ms message={label}{variant} dispatch={:.2}ms settle={:.2}ms",
            elapsed_ms,
            dispatch_ms,
            (elapsed_ms - dispatch_ms).max(0.0),
        );
        // A new or opened drawing is one long step, and idle frames
        // push it out of the ring before the text is copied (#6365).
        if elapsed_ms >= 250.0 {
            crate::perf_record_diagnostic!("{line}");
        } else {
            crate::perf_record!("{line}");
        }
    }
}

impl OpenCADStudio {
    pub(super) fn refresh_command_prompt(&mut self) {
        // After every message, mirror the active command step's prompt so
        // its history line stays pinned (non-fading) until the step changes.
        // A pending client pick (`user_select` / `getpoint`) pins its labeled
        // request line the same way while no command owns the prompt.
        // A plugin command waiting for its frame names itself (#3650).
        let prompt = self
            .plugin_frame_prompt()
            .or_else(|| {
                self.tabs[self.active_tab].active_cmd.as_ref().map(|c| {
                    match (&self.point_ui.point_name, c.point_field()) {
                        // The point name the point creation settings ask is
                        // the step's line, not the command's own field.
                        (crate::app::civil::PointName::Asking, Some(_)) => {
                            crate::t!("Enter a point name:").into_owned()
                        }
                        _ => c.prompt(),
                    }
                })
            })
            // A step with nothing to ask yet keeps no line.
            .filter(|prompt| !prompt.is_empty())
            .or_else(|| self.palettes.graphic_attributes.fill_close_prompt())
            .or_else(|| self.pending_pick_label());
        // In Remove mode a selection step asks "Remove objects:" in place of
        // its own wording, whatever the command, until Add turns it back.
        let gathering = self.tabs[self.active_tab]
            .active_cmd
            .as_ref()
            .is_some_and(|c| {
                c.selection_gathering()
                    .is_some_and(|cap| cap.is_selection_gathering())
            });
        let prompt = match prompt {
            Some(p) if gathering && self.selection_ui.select_remove_mode => {
                Some(match p.split_once("  ") {
                    Some((cmd, _)) => crate::t!("%{cmd}  Remove objects:", cmd = cmd).into_owned(),
                    None => crate::t!("Remove objects:").into_owned(),
                })
            }
            other => other,
        };
        // A clicked box waiting for its opposite corner asks for it, with the
        // paths that may take its place as its options.
        let box_step = self.box_corner_step();
        let prompt = match &box_step {
            Some((text, _)) => Some(text.clone()),
            None => prompt,
        };
        // After each "N found" line the selection step asks again, under it.
        if std::mem::take(&mut self.selection_ui.selection_reprompt) && gathering {
            self.command_line.set_step_prompt(None);
        }
        if self.tabs[self.active_tab].active_cmd.is_some() {
            self.command_line.claim_used = self.command_line.claimed;
        } else if std::mem::take(&mut self.command_line.claim_used) {
            self.command_line.claimed = false;
        }
        self.command_line.set_step_prompt(prompt);
        // Mirror the step's clickable options so they render as buttons (#304).
        let opts = box_step
            .map(|(_, options)| options)
            .or_else(|| {
                self.tabs[self.active_tab]
                    .active_cmd
                    .as_ref()
                    .map(|c| c.options())
            })
            .or_else(|| {
                self.palettes
                    .graphic_attributes
                    .pending_fill_close
                    .as_ref()
                    .map(|_| {
                        vec![
                            crate::command::CmdOption::new("Yes", "Y"),
                            crate::command::CmdOption::new("No", "N"),
                        ]
                    })
            })
            .unwrap_or_default();
        self.command_line.set_step_options(opts);
    }

    /// Rebuilds the palettes whose drawing changed.
    pub(super) fn refresh_watching_palettes(&mut self, task: Task<Message>) -> Task<Message> {
        // The block panel watches the drawing's block list and rebuilds its
        // thumbnails whenever the names change (BLOCK define, file open, …).
        self.refresh_block_palette_if_stale();
        if self.panels_shown.show_block_palette {
            self.ensure_block_previews();
        }
        if self.block_gallery_open() {
            self.ensure_gallery_previews();
        }
        // What this message changed is only known while it is handled.
        self.block_dialogs.block_palette.change_hint = Default::default();
        // The Reference Manager watches the active drawing and re-scans when
        // the palette is open on another tab's entries.
        self.refresh_xref_manager_if_stale();
        // The palette can retain its selected row across opening or a refresh.
        // Inspect that row on this boundary, just as an explicit first click does.
        let task = if self.panels_shown.show_external_references
            && self.xref_ui.xref_manager.ifc_details.is_none()
        {
            Task::batch([task, self.select_ifc_reference_details()])
        } else {
            task
        };
        // Count mode recolours its references after the drawing changes.
        self.refresh_count_if_stale();
        // The Geometry Cleanup palette scans its objects again; a large scan
        // starts off the UI thread.
        self.refresh_geometry_cleanup_if_stale();
        // The Selection Sets palette builds its rows again when a set, a
        // layer or an object changed.
        self.refresh_named_selections_palette();
        // What the Visibility States palette fades follows every change.
        if self.palettes.bricscad_visibility.show_hidden {
            self.apply_named_selection_reveal();
        }
        self.refresh_keynotes_palette();
        self.refresh_view_templates_window();
        Task::batch([task, self.geometry_cleanup_start_job()])
    }

    /// Drops the tracking points and guides of a point prompt that has ended.
    pub(super) fn drop_idle_tracking(&mut self) {
        // OTRACK acquires tracking points only while a command or grip drag is
        // running; drop them once neither is active so the temporary tracking
        // points / vectors disappear when the command ends (issue #64). A grip
        // drag's polar/ortho guide sets the vector with no tracking point, so
        // it is dropped too (#1456), and so is an acquired Parallel
        // reference, whose ∥ marker otherwise stays on the drawing (#4741).
        let i = self.active_tab;
        if self.tabs[i].active_cmd.is_none()
            && self.tabs[i].active_grip.is_none()
            && (!self.snapper.tracking_points.is_empty()
                || self.otrack.otrack_active.is_some()
                || self.snapper.parallel_ref.is_some())
        {
            self.snapper.clear_tracking();
            self.otrack.otrack_active = None;
            self.otrack.otrack_cross = None;
            self.otrack.otrack_kind = None;
        }
        // The guides drawn as preview wires belong to the point prompt too. Most
        // commands drop their whole preview as they end; one that does not left
        // its tracking line in the drawing for good (#6374).
        if self.tabs[i].active_cmd.is_none() && self.tabs[i].active_grip.is_none() {
            let is_guide = |wire: &crate::scene::WireModel| {
                matches!(&*wire.name, "__otrack_guide__" | "__polar_guide__")
            };
            if self.tabs[i].scene.previews.preview_wires.iter().any(is_guide) {
                let mut wires = std::mem::take(&mut self.tabs[i].scene.previews.preview_wires);
                wires.retain(|wire| !is_guide(wire));
                self.tabs[i].scene.set_preview_wires(wires);
            }
        }
        // The hovered-centre cue belongs to the point prompt that found it:
        // kept past it, it came back at the next command's first prompt, in
        // whichever drawing, until the cursor passed near it (#5641).
        if self.tabs[i].active_cmd.is_none() && self.tabs[i].active_grip.is_none() {
            self.snapper.centre_cue = None;
        }
    }

    /// Says that a file dialog could not be shown, which otherwise looks as if
    /// the command did nothing.
    pub(super) fn report_missing_file_dialog(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        if crate::sys::dialog_watch::take_failed() {
            self.command_line.push_error(
                crate::t!("No file dialog could be shown: this desktop has neither a file portal nor zenity. Install zenity, or xdg-desktop-portal with the part for your desktop.").as_ref(),
            );
        }
    }

    /// Prints what the drawing's followers (centre marks, corridors, composite
    /// surfaces) had to say.
    pub(super) fn report_scene_notices(&mut self) {
        if let Some(tab) = self.tabs.get_mut(self.active_tab) {
            let notices = std::mem::take(&mut tab.scene.annotation_edits.center_notices);
            for notice in notices {
                self.command_line.push_output(&notice);
            }
            for notice in std::mem::take(&mut tab.scene.view_marks.notices) {
                self.command_line.push_info(&notice);
            }
            tab.scene.watch_civil_followers();
            for left in std::mem::take(&mut tab.scene.civil_follow.notices) {
                let gone: Vec<String> = left.gone.iter().map(crate::app::commands::corridor_panels::gone_name).collect();
                self.command_line.push_error(&match left.reason {
                    None if !gone.is_empty() => crate::app::commands::corridor_panels::gone_said(&left.name, &gone),
                    None => crate::tf!("Corridor {} is out of date: it keeps the sections the drawing holds, because rebuilding it here would lose some of them.", left.name),
                    Some(reason) => crate::tf!("Corridor {} was not rebuilt: {}.", left.name, reason),
                });
            }
            for failed in std::mem::take(&mut tab.scene.composite_rebuilds.notices) {
                self.command_line.push_error(&crate::tf!(
                    "Composite surface \"{}\" was not updated and keeps its old shape: {}.",
                    failed.name,
                    failed.reason
                ));
            }
        }
    }

    pub(super) fn track_options_child(&mut self, from_options: bool) {
        // A window opened from Options (shortcuts, aliases, a colour, units,
        // plot, plugins) is its child: closing it comes back to Options.
        if from_options
            && self.active_modal.is_some()
            && self.active_modal != Some(crate::app::ModalKind::Options)
        {
            self.options_dialog.options_child = self.active_modal;
        } else if self.options_dialog.options_child.is_some_and(|child| {
            // Parked between two messages it is still open.
            let parked = self.tool_open(child) && self.tool_ui.tool_focus != Some(child);
            self.active_modal != Some(child) && !parked
        }) {
            // It closed some other way (OK, Apply): Options comes back too.
            self.options_dialog.options_child = None;
            if self.active_modal.is_none() {
                self.active_modal = Some(crate::app::ModalKind::Options);
                self.reset_modal_geometry();
            }
        }
    }

    /// Shows the ribbon tab that the state of the drawing calls for.
    pub(super) fn sync_context_ribbon(&mut self, pointer_motion: bool) {
        let block_editing = self
            .tabs
            .get(self.active_tab)
            .is_some_and(|tab| tab.active_block_edit.is_some());
        let testing = self
            .tabs
            .get(self.active_tab)
            .is_some_and(|tab| tab.block_test.is_some());
        if testing {
            self.ribbon.set_block_editing(false);
            self.ribbon.set_block_testing(true);
        } else {
            self.ribbon.set_block_testing(false);
            self.ribbon.set_block_editing(block_editing);
        }
        let cells_picked = !testing
            && !block_editing
            && self
                .tabs
                .get(self.active_tab)
                .is_some_and(|tab| tab.scene.session.selection_set.table_cells.is_some());
        self.ribbon.set_table_cell_context(cells_picked);
        // The Text Editor tab follows the in-place text editor, the Hatch
        // tab the running hatch command or the one selected hatch.
        if !pointer_motion {
            // The Layout tab comes first: the tabs a selection or an editor
            // opens go over it.
            self.sync_layout_tab(testing || block_editing);
            self.sync_text_editor_ribbon();
            let blocked = testing
                || block_editing
                || cells_picked
                || crate::ui::ribbon::text_editor::open();
            self.sync_hatch_ribbon(blocked);
            self.sync_power_dim_ribbon();
            // The Image tab follows a selection of raster images only.
            self.sync_image_tab(blocked);
        }
    }

    pub(super) fn release_panel_keys(&mut self, inner_msg: &Message) {
        // A click in the drawing or typing a command hands the keys back
        // from the Layer manager's table and the panel lists.
        if matches!(
            inner_msg,
            Message::Viewport(ViewportMsg::LeftPressAt(_))
                | Message::Viewport(ViewportMsg::LayoutPressAt { .. })
                | Message::Viewport(ViewportMsg::LeftPress)
                | Message::Pane(PaneMsg::Press(_))
                | Message::Pane(PaneMsg::PressAt(..))
                | Message::CommandInput(_)
                | Message::CommandLine(CommandLineMsg::AppendChar(_))
        ) {
            if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                tab.layers.keys_active = false;
            }
            self.xref_ui.xref_manager.keys_active = false;
            self.palettes.files_palette.keys_active = false;
            self.panel_lists_release_keys();
            // A click in the drawing between commands takes the next
            // command's keys back from a clicked command line (#5757).
            if !matches!(inner_msg, Message::CommandInput(_) | Message::CommandLine(_))
                && self.tabs[self.active_tab].active_cmd.is_none()
            {
                self.command_line.claimed = false;
            }
        }
    }
}
