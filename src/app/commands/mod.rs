#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod docx_import;
use super::{Message, OpenCADStudio};
use crate::command::CadCommand;
use iced::Task;
use std::path::PathBuf;

mod anno_scaling;
mod clip_boundary;
mod follow_line;
#[cfg(test)]
mod follow_line_tests;
mod survey_label;
mod topo_grid;
mod cell_and_space_tools;
mod layer_targets;
mod legend;
mod attdef;
mod attout;
mod attman;
mod block_cmdline;
mod blocks;
mod bscale;
mod xlayer;
pub(crate) mod blockvars;
#[cfg(test)]
mod celweight_tests;
pub(crate) mod center_vars;
pub(crate) mod default_vars;
pub(crate) mod purge;
#[cfg(test)]
mod hatch_panel_typed_tests;
#[cfg(test)]
mod linetype_cmd_tests;
#[cfg(test)]
mod linetype_imperial_tests;
#[cfg(test)]
mod mview_model_tests;
#[cfg(test)]
mod setvar_readout_units_tests;
#[cfg(test)]
mod sysvar_handler_units_tests;
#[cfg(test)]
mod typed_args_tests;
#[cfg(test)]
mod typed_prompt_args_tests;
#[cfg(test)]
mod refused_input_tests;
#[cfg(test)]
mod drafting_aid_tests;
#[cfg(test)]
mod typed_setvar_tests;
#[cfg(test)]
mod unitmode_setvar_tests;
#[cfg(test)]
mod zoom_previous_tests;

/// The library folder and the catalog are one per process.
#[cfg(test)]
pub(crate) fn linetype_library_lock() -> std::sync::MutexGuard<'static, ()> {
    static LIBRARY: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LIBRARY
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}
mod revcloud_vars;
pub(crate) use layer_variable::command_layer_variable;
pub(crate) use parts_list::{listed_viewport, PartsListDialog};
pub(crate) use plan_sheets_window::PlanSheetsDialog;
pub(crate) use purge::purge_pass;
pub(crate) mod block_editor_vars;
mod bricscad_visibility;
mod bvisibility;
mod count;
mod cui_files;
mod cui_partial;
#[cfg(test)]
mod audit_erased_tests;
#[cfg(test)]
mod cutbase_tests;
mod dash;
mod dash_group;
mod dash_settings;
pub(in crate::app) mod block_search;
#[cfg(not(target_arch = "wasm32"))]
pub(in crate::app) mod dwg_convert;
pub(in crate::app) mod export_layout;
pub(in crate::app) mod measure_area;
pub(in crate::app) mod measure_length;
pub(in crate::app) mod measure_list;
pub(in crate::app) mod standards;
mod plot_stamp;
mod dgn_import;
mod geometry_cleanup;
mod quick_profile;
mod quick_profile_bodies;
mod quick_profile_steps;
mod surface_explorer;
#[cfg(test)]
mod surface_explorer_tests;
#[cfg(test)]
mod quick_profile_tests;
#[cfg(test)]
mod quick_profile_clouds_tests;
#[cfg(test)]
mod quick_profile_bodies_tests;
#[cfg(test)]
mod quick_profile_steps_tests;
#[cfg(test)]
mod geometry_cleanup_tests;
mod ifc_plan;
mod ifc_xref_actions;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod ifc_work;
#[cfg(test)]
mod layer_variable_tests;
#[cfg(test)]
mod list_units_tests;
#[cfg(test)]
mod massprop_units_tests;
pub(in crate::app) mod massprop;
#[cfg(test)]
mod named_selection_reveal_tests;
#[cfg(test)]
mod named_selection_unhide_tests;
mod dim_text_side;
mod keynotes;
#[cfg(test)]
mod keynotes_tests;
mod named_selections;
mod named_selections_palette;
#[cfg(test)]
mod named_selections_palette_tests;
#[cfg(test)]
mod named_selections_tests;
#[cfg(test)]
mod repeat_finished_tests;
#[cfg(test)]
mod repeat_internal_tests;
pub(in crate::app) use cui_files::pick_import;
pub(in crate::app) use dgn_import::read_reference_drawings;
pub(in crate::app) use geometry_cleanup::SCAN_TASK as GEOMETRY_CLEANUP_SCAN_TASK;
pub(in crate::app) use image_bind::IMAGE_BIND_TASK;
pub(in crate::app) use named_selections::{
    set_target_caption, NamedSelectionSaveError, SetTargetRow,
};
mod dim;
mod dim_cmd;
mod dim_inspect;
pub(crate) mod display;
mod draw;
pub(crate) mod extraction_eval;
mod field;
mod fileops;
pub(in crate::app) use fileops::is_undo_option;
mod group_display;
mod hatch_dialogs;
mod hatch_tab;
mod image_tab;
mod layout_tab;
mod hatch_vars;
mod modemacro;
mod layer_variable;
mod log_file;
pub(crate) use log_file::{
    set_log_file_folder, set_log_file_mode,
};
mod anno_scale_prompt;
mod shrink_wrap;
mod surface_list;
pub(in crate::app) mod composite_surface;
mod conform_surface;
pub(crate) mod change_elevation;
mod corridor_panels;
pub(crate) mod section_volumes;
pub(crate) mod section_sheets;
pub(crate) mod pointcloud_classify;
pub(crate) mod stockpile_volume;
mod surface_offset;
mod cutfill_map;
mod conform_drainage;
mod conform_string;
pub(in crate::app) mod extend_grade;
pub(in crate::app) mod alignment_report;
mod mc_export;
mod plan_sheets;
mod plan_sheets_window;
mod review_notes;
mod conform_point;
/// Millimetres in a drawing unit; a unitless drawing is taken as metres.
pub(in crate::app) fn units_mm(insertion_units: i16) -> f64 {
    conform_surface::units(insertion_units).0
}

pub(crate) mod alignment_import;
mod import_points;
pub(in crate::app) mod string_name;
mod property_sets;
#[cfg(test)]
mod property_sets_tests;
mod process_linework;
pub(super) mod point_tools;
mod parts_list;
mod point_table;
mod parcel_table;
mod surface_style;
mod surface_elevations;
pub(crate) mod surfaces;
pub(crate) mod parcels;
pub(crate) mod feature_lines;
pub(crate) mod grading;
mod dem_files;
mod drape_image;
mod hyperlink;
mod image_bind;
mod inquiry;
pub(crate) mod layer_file_reads;
mod layerprops;
pub(in crate::app) mod layers;
mod model_import;
#[doc(hidden)]
#[cfg(any(test, not(target_arch = "wasm32")))]
pub use model_import::ModelImportBenchHarness;
mod ole;
mod mtext_toolbar;
mod pc_colormap;
mod pc_extract;
mod pdf_dialogs;
pub(crate) mod pdf_import;
mod pdf_password;
mod pdf_shx_text;
mod pdf_underlay;
pub(crate) mod plotvars;
mod cloud_georeference;
mod cloud_adjust;
mod cloud_align;
mod cloud_compare;
mod cloud_hide;
mod cloud_weed;
mod point_cloud;
mod refedit;
pub(crate) mod sheet_set;
mod spell;
pub(in crate::app) mod toolbar;
pub(crate) use spell::{
    custom_words, dictionary_languages, misspelled, read_word_file, release_speller,
    spelling_suggestions, write_word_file,
};
mod styleprops;
pub(in crate::app) mod table_cells;
mod table_style_var;
mod text_edit;
mod text_layer;
mod traverse;
pub(crate) mod ucsfollow;
mod user_commands;
mod workspace_cmd;
pub(in crate::app) use user_commands::UserRun;
pub(in crate::app) mod view;
pub(in crate::app) mod view_marks;
pub(in crate::app) use view_marks::VIEWPORT_NAME_FIELD;
mod view_presets;
mod view_template_rows;
pub(in crate::app) use view_template_rows::VIEW_TEMPLATE_FIELD;
#[cfg(test)]
mod view_template_rows_tests;
#[cfg(test)]
mod view_ucs_name_tests;
mod view_templates;
mod view_templates_window;
pub(crate) use view_templates_window::ViewTemplatesDialog;
#[cfg(test)]
mod view_template_import_tests;
#[cfg(test)]
mod view_template_layers_tests;
#[cfg(test)]
mod view_templates_tests;
#[cfg(test)]
mod view_templates_window_tests;
mod viewport_areas;
#[cfg(test)]
mod viewport_areas_tests;
mod xclip;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod upright_clip_tests;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod clip_depth_tests;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod frame_in_block_tests;
mod xref_attach;

// `DrawOrderRefCommand` lives in the `view` family file but is referenced by
// path (`commands::DrawOrderRefCommand`) from `update.rs`, so re-export it at
// the module root to keep that path valid.
pub(crate) use view::DrawOrderCommand;
use crate::ui::messages::FileOpenMsg;

/// An application command started by its name whose start needs the
/// application: its panels, dialogs, undo or the active drawing. Registered
/// next to its handler (`inventory::submit!`); `dispatch_families` starts any
/// registered one after the command modules' own `CommandStart`s. `start`
/// gets the application, the command text and the active tab, and ends by
/// recording the command (`finish_dispatch`) unless it returns early.
pub(crate) struct AppCommandStart {
    pub names: &'static [&'static str],
    pub start: AppStartFn,
    /// A step that another command or a button sends, not a command that a
    /// user types: it is not in [`command_names`].
    pub internal: bool,
}

type AppStartFn = fn(&mut OpenCADStudio, &str, usize) -> Option<Task<Message>>;

impl AppCommandStart {
    /// A command that a user types.
    pub(crate) const fn new(names: &'static [&'static str], start: AppStartFn) -> Self {
        Self {
            names,
            start,
            internal: false,
        }
    }

    /// A step that another command or a button sends.
    pub(crate) const fn internal(names: &'static [&'static str], start: AppStartFn) -> Self {
        Self {
            names,
            start,
            internal: true,
        }
    }
}

inventory::collect!(AppCommandStart);

/// Every command name that a user can type, built in: the names of the
/// start registrations ([`crate::command::CommandStart`], [`AppCommandStart`])
/// that are not internal, and the names of [`crate::command::CommandRegistration`].
/// A registration with more words (`ZOOM EXTENTS`) is a command and its
/// option, so only its first word is a name. Autocomplete, HELP, the alias
/// and shortcut checks and the `commands` automation request read this list,
/// so a command that runs is offered without a second entry.
pub(crate) fn command_names() -> &'static [&'static str] {
    static NAMES: std::sync::OnceLock<Vec<&'static str>> = std::sync::OnceLock::new();
    NAMES.get_or_init(|| {
        let commands = inventory::iter::<crate::command::CommandStart>
            .into_iter()
            .filter(|start| !start.internal)
            .flat_map(|start| start.names.iter().copied());
        let app_commands = inventory::iter::<AppCommandStart>
            .into_iter()
            .filter(|start| !start.internal)
            .flat_map(|start| start.names.iter().copied());
        let mut names: Vec<&'static str> = commands
            .chain(app_commands)
            .filter(|name| !name.contains(' '))
            .chain(crate::command::all_registered_command_names())
            .collect();
        names.sort_unstable();
        names.dedup();
        names
    })
}

/// What the command line suggests: the commands, and the system variables
/// typed the same way (HPGAPTOL), which list in their own group (#5373).
pub(crate) fn command_line_names() -> &'static [&'static str] {
    static NAMES: std::sync::OnceLock<Vec<&'static str>> = std::sync::OnceLock::new();
    NAMES.get_or_init(|| {
        let mut names: Vec<&'static str> = command_names()
            .iter()
            .copied()
            .chain(crate::modules::registry::system_variables())
            .collect();
        names.sort_unstable();
        names.dedup();
        names
    })
}

/// Whether `name` is a step that another command or a button sends: a start
/// registration marked internal. Typed input and scripts refuse it.
pub(crate) fn is_internal_step(name: &str) -> bool {
    static NAMES: std::sync::OnceLock<Vec<&'static str>> = std::sync::OnceLock::new();
    NAMES
        .get_or_init(|| {
            let commands = inventory::iter::<crate::command::CommandStart>
                .into_iter()
                .filter(|start| start.internal)
                .flat_map(|start| start.names.iter().copied());
            let app_commands = inventory::iter::<AppCommandStart>
                .into_iter()
                .filter(|start| start.internal)
                .flat_map(|start| start.names.iter().copied());
            commands.chain(app_commands).collect()
        })
        .iter()
        .any(|step| step.eq_ignore_ascii_case(name))
}

/// An application command written with its arguments on the line, such as
/// `VSCURRENT FLAT` or `DRAWORDER FRONT`: registered by the text it starts
/// with, and started like an [`AppCommandStart`] with the whole line.
pub(crate) struct AppCommandPrefix {
    pub prefix: &'static str,
    pub start: fn(&mut OpenCADStudio, &str, usize) -> Option<Task<Message>>,
}

inventory::collect!(AppCommandPrefix);

/// An application command recognised by a test of its own rather than a
/// name or a prefix (a family of generated names, such as the civil point
/// commands' `Kind::of`): tried after the names and prefixes.
pub(crate) struct AppCommandMatch {
    pub matches: fn(&str) -> bool,
    pub start: fn(&mut OpenCADStudio, &str, usize) -> Option<Task<Message>>,
}

inventory::collect!(AppCommandMatch);

/// A dispatch family: a handler that reads the command text itself and
/// answers `None` for a line that is not its own. The families are tried
/// after the registered names, prefixes and matchers, lowest `order` first;
/// the order is what decides between two families that would both answer.
pub(crate) struct AppCommandFamily {
    pub order: u16,
    pub dispatch: fn(&mut OpenCADStudio, &str, usize) -> Option<Task<Message>>,
}

inventory::collect!(AppCommandFamily);

/// A family answered inside a running command: a setting or a command that
/// must not end the command it is typed in (the annotation scaling and Block
/// Editor variables; BCONSTRUCTION, which outside the Block Editor only says
/// why). Tried before the running command ends and before the registered
/// names; answers `None` for a line that is not its own. The families do not
/// share a name, so their order does not matter.
pub(crate) struct AppTransparentFamily {
    pub dispatch: fn(&mut OpenCADStudio, &str, usize) -> Option<Task<Message>>,
}

inventory::collect!(AppTransparentFamily);

/// Retain archive units whose application-command inventory is otherwise only
/// reachable through their constructors on Wasm.
#[cfg(target_arch = "wasm32")]
pub(super) fn retain_web_registrations() {
    blocks::retain_web_registrations();
}

/// The registered families in their order.
fn families() -> &'static [&'static AppCommandFamily] {
    static SORTED: std::sync::OnceLock<Vec<&'static AppCommandFamily>> = std::sync::OnceLock::new();
    SORTED.get_or_init(|| {
        let mut all: Vec<_> = inventory::iter::<AppCommandFamily>.into_iter().collect();
        all.sort_by_key(|family| family.order);
        all
    })
}

/// Whether command line or macro `line` starts something only the
/// application knows: an app command (by name, prefix or test), a ribbon
/// command, or a point modifier. [`crate::ui::runnable`] asks it for what
/// it does not know itself.
fn starts_something(line: &str) -> bool {
    /// The names and prefixes of the app commands, in capitals.
    static APP: std::sync::OnceLock<(rustc_hash::FxHashSet<String>, Vec<String>)> =
        std::sync::OnceLock::new();
    let (names, prefixes) = APP.get_or_init(|| {
        let names = crate::command::all_registered_command_names()
            .into_iter()
            .chain(
                inventory::iter::<AppCommandStart>
                    .into_iter()
                    .flat_map(|start| start.names.iter().copied()),
            )
            .map(str::to_ascii_uppercase)
            .collect();
        let prefixes = inventory::iter::<AppCommandPrefix>
            .into_iter()
            .map(|start| start.prefix.to_ascii_uppercase())
            .collect();
        (names, prefixes)
    });
    // As written (after a leading `^C^C`), and without its `_`, `-` or `'`
    // prefix: either may be what a command, the ribbon or a point modifier
    // knows.
    // A macro as the command line it stands for (`^C^C_MESH;_BOX` →
    // `MESH BOX`).
    let plain = crate::ui::cui::xml::macro_as_line(line).unwrap_or_default();
    let raw = crate::ui::cui::xml::without_cancels(line).trim_start_matches('\'').to_ascii_uppercase();
    let bare = raw.trim_start_matches(['_', '\'', '-']).to_string();
    let plain = plain.trim_start_matches('\'').to_ascii_uppercase();
    [raw, bare, plain].iter().filter(|upper| !upper.is_empty()).any(|upper| {
        let verb = upper.split([' ', ';']).next().unwrap_or_default();
        names.contains(verb)
            || crate::ui::command_table::ribbon_commands().contains_key(upper)
            || prefixes.iter().any(|prefix| upper.starts_with(prefix))
            || inventory::iter::<AppCommandMatch>
                .into_iter()
                .any(|start| (start.matches)(upper) || (start.matches)(verb))
            || is_point_modifier_token(verb)
    })
}

/// Hand [`crate::ui::runnable`] the application's part of its check.
pub(crate) fn publish_runnable() {
    crate::ui::runnable::publish_app(starts_something);
}

/// Whether `cmd` is a tool of the Hatch, the POWERDIM or the Text Editor tab: it changes
/// what is being made and starts no command.
pub(in crate::app) fn is_context_tool(cmd: &str) -> bool {
    matches!(
        cmd.split_whitespace().next(),
        Some(crate::modules::hatch_editor::VERB | crate::modules::annotate::powerdim::VERB | "_MTED")
    )
}

/// A point modifier a toolbar button sends (`_ENDP`, `_FROM`, ...): only
/// these macro words, so a button running INSERT or INTERSECT stays a command.
pub(crate) fn is_point_modifier_token(cmd: &str) -> bool {
    crate::ui::cui::xml::is_point_modifier(cmd)
}

impl OpenCADStudio {
    /// First `"{prefix}{n}"` (n ≥ 1) not already used by a block record in the
    /// active drawing. Used to auto-name a paste-as-block definition.
    pub(super) fn unique_block_name(&self, prefix: &str) -> String {
        let i = self.active_tab;
        let mut n = 1;
        loop {
            let name = format!("{prefix}{n}");
            if self.tabs[i]
                .scene
                .session.document
                .block_records
                .get(&name)
                .is_none()
            {
                return name;
            }
            n += 1;
        }
    }

    /// Per-command start state every new command begins from — also used by
    /// entry points that install a command without going through dispatch
    /// (the block palette), so they don't inherit the previous command's last
    /// point, snaps or dynamic-input values. (#1525)
    pub(in crate::app) fn reset_command_start_state(&mut self, i: usize) {
        self.tabs[i].measurement.clear();
        // A command parked behind a transparent zoom / MTP goes with it.
        self.tabs[i].suspended_cmd = None;
        self.tabs[i].transparent_resume = false;
        // So does a 'FILTER / 'QSELECT waiting to hand objects back to it.
        self.selection_ui.transparent_select = None;
        // Starting any command leaves interactive navigation modes (their own
        // command arms below re-enable the selected one).
        self.tabs[i].pan_mode = false;
        self.tabs[i].orbit_mode = false;
        self.tabs[i].zoom_dynamic_mode = false;
        // Reset the last committed point so the first click of the new command
        // is not constrained by ortho/polar relative to a previous command's endpoint.
        if let Some(point) = self.point_input.last_point.take() {
            self.point_input.last_entered_point = Some((self.point_input.last_point_drawing, point));
        }
        self.point_input.last_point_drawing =
            (self.tabs[i].id, self.tabs[i].document_generation);
        // A new command collects its own points, so the previous command's
        // accepted snaps must not leak into it.
        self.clear_accepted_snaps();
        self.snapper.clear_override();
        self.snapper.end_cycle();
        // Starting a command restarts the right-click cycle, so its first
        // right-click acts as Enter rather than opening the context menu.
        self.tabs[i]
            .scene
            .selection
            .borrow_mut()
            .input
            .right_click_entered = false;
        // A fresh command starts at the polar/cartesian default — clear
        // any `,`-driven reshape and locked dynamic-input values from a
        // previous command. Otherwise a bare Enter on the first point prompt
        // can commit that stale coordinate instead of accepting the command's
        // default (LIMITS then compares an unintended lower-left point with
        // the displayed default upper-right).
        self.dyn_ui.dyn_user_reshaped = false;
        self.dyn_ui.dyn_coord_absolute = self.prefs.dyn_pointer_absolute;
        self.dyn_ui.dyn_coord_wcs = false;
        self.dyn_ui.dyn_at_typed = false;
        self.tabs[i].dyn_fields.clear();
        self.tabs[i].dyn_active = 0;
    }

    /// Run a line the application built for itself, as `dispatch_command`
    /// does, but keep it out of the right-click Repeat menu and the up-arrow
    /// recall: it is not a command the user ran (#2170). Only those two
    /// lists are put back: the command Enter repeats is not, and a line a
    /// plugin defers runs later and is recorded then.
    pub(in crate::app) fn dispatch_unrecorded(&mut self, cmd: &str) -> Task<Message> {
        let recent = self.command_line.recent_commands.clone();
        let recall = self.command_line.cmd_recall.clone();
        let task = self.dispatch_command(cmd);
        self.command_line.recent_commands = recent;
        self.command_line.cmd_recall = recall;
        task
    }

    pub(super) fn dispatch_command(&mut self, cmd: &str) -> Task<Message> {
        self.dispatch_command_from(cmd, CommandSource::Program)
    }

    /// Run a command the user picked by its name, as `dispatch_command` does,
    /// and make it the one Enter repeats, also when it ends at once.
    pub(in crate::app) fn dispatch_user_command(&mut self, cmd: &str) -> Task<Message> {
        self.dispatch_command_from(cmd, CommandSource::User)
    }

    fn dispatch_command_from(&mut self, cmd: &str, source: CommandSource) -> Task<Message> {
        self.recorded(|_| Some(cmd.trim().to_string()), |app| app.dispatch_command_now(cmd, source))
    }

    fn dispatch_command_now(&mut self, cmd: &str, source: CommandSource) -> Task<Message> {
        // A command started from a grip mode is set up again after this.
        self.grip_edit.grip_mode_cycle = None;
        // A Text Editor tool works on the open editor, which stays open.
        if let Some(task) = self.dispatch_text_editor_tool(cmd) {
            return task;
        }
        if let Some(task) = self.dispatch_hatch_tool(cmd) {
            return task;
        }
        if let Some(task) = self.dispatch_power_dim_tool(cmd) {
            return task;
        }
        // Another command ends the in-place text editor, keeping what was
        // typed (#4160); a transparent command leaves it open.
        if self.text_inline.is_some() && !cmd.trim_start().starts_with('\'') {
            let i = self.active_tab;
            self.text_inline_commit();
            self.tabs[i].suspended_cmd = None;
            self.pending.pending_command_editor_text = None;
        }
        self.remember_selection_before_command(cmd);
        let task = self.dispatch_command_inner(cmd, source);
        self.ask_annotation_scale_if_first();
        self.clear_idle_tool_highlight();
        task
    }

    /// SELECTPREVIOUS hands back the set a command started with, so capture the
    /// live selection whenever a user command begins. Answers fed to a running
    /// command, internal `_` dispatches and SELECTPREVIOUS itself leave it
    /// alone; otherwise the set being gathered would overwrite the one to
    /// restore.
    fn remember_selection_before_command(&mut self, cmd: &str) {
        let i = self.active_tab;
        if self.tabs[i].active_cmd.is_some() || self.active_modal.is_some() {
            return;
        }
        let verb = cmd.split([' ', ':']).next().unwrap_or(cmd);
        if verb.starts_with('_') || verb.starts_with('\'') {
            return;
        }
        if verb.eq_ignore_ascii_case("SELECTPREVIOUS") {
            return;
        }
        self.tabs[i].scene.remember_selection_set();
    }

    /// Run a ribbon command. A `;` stands for Enter, as in a menu macro: each
    /// part answers the running command's prompt, or starts a command when
    /// none runs (`PDFIMPORT;FILE`).
    pub(super) fn dispatch_ribbon_command(&mut self, cmd: &str) -> Task<Message> {
        if let Some(task) = self.dispatch_text_editor_tool(cmd) {
            return task;
        }
        if let Some(task) = self.dispatch_hatch_tool(cmd) {
            return task;
        }
        if let Some(task) = self.dispatch_power_dim_tool(cmd) {
            return task;
        }
        if self.mtext_editor.is_some() {
            self.mtext_cancel();
        }
        // `$M=` macro: the DIESEL string's value is the macro that runs.
        if cmd.trim_start().starts_with("$M=") {
            let run = self.worked_out_macro(cmd);
            return self.update(Message::MenuCommand(run));
        }
        if !cmd.contains(';') {
            // An object snap button (`_ENDP`, `_FROM`, ...) answers the
            // running point prompt; with none it does nothing.
            if is_point_modifier_token(cmd) {
                return if self.point_modifier_step(self.active_tab) {
                    self.feed_active_cmd(cmd.trim())
                } else {
                    Task::none()
                };
            }
            // As Ctrl+Z: one Enter too many after a click must not undo more.
            if matches!(cmd, "U" | "UNDO" | "REDO" | "MREDO") {
                return self.dispatch_command(cmd);
            }
            return self.dispatch_user_command(cmd);
        }
        let i = self.active_tab;
        let mut tasks = Vec::new();
        for part in cmd.split(';') {
            tasks.push(if self.tabs[i].active_cmd.is_some() {
                self.feed_active_cmd(part)
            } else {
                self.dispatch_user_command(part)
            });
        }
        Task::batch(tasks)
    }

    /// Turn the ribbon highlight off when the command just dispatched left
    /// nothing running: no interactive command, dialog or navigation mode.
    /// One-shot commands (view changes, clipboard, toggles, audits…) would
    /// otherwise leave it lit forever; interactive commands and dialog owners
    /// keep theirs until the command end / modal close clears it. (#355)
    pub(in crate::app) fn clear_idle_tool_highlight(&mut self) {
        let i = self.active_tab;
        if self.tabs[i].active_cmd.is_none()
            && self.active_modal.is_none()
            && !self.tabs[i].pan_mode
            && !self.tabs[i].orbit_mode
            && !self.tabs[i].zoom_dynamic_mode
        {
            self.ribbon.deactivate_tool();
        }
    }

    /// Dispatch a verb typed at the interactive command line, falling back to
    /// the closest autocomplete suggestion when the verb matches no command
    /// family. Lets a partial command run on Enter (`BAC` → `BACKGROUND`),
    /// the standard DWG command-line behavior. The fallback only fires for
    /// genuinely unknown verbs, so complete aliases that resolve through a
    /// dispatch family (`LT`, `ZO`, …) still run as typed. Programmatic
    /// callers (ribbon, plugins, headless automation) use `dispatch_command`
    /// and never get silent substitution.
    pub(super) fn dispatch_command_or_suggest(&mut self, cmd: &str) -> Task<Message> {
        if self.refuse_typed_internal_step(cmd) {
            return Task::none();
        }
        let task = self
            .recorded(|_| Some(cmd.trim().to_string()), |app| app.dispatch_command_inner(cmd, CommandSource::Typed));
        self.ask_annotation_scale_if_first();
        self.clear_idle_tool_highlight();
        task
    }

    /// The internal step that the typed line `line` names, if any: its first
    /// word, also without the `'`, `_` and `.` prefixes (dispatch tries a name
    /// without them when it does not know it), or the command its alias
    /// stands for.
    pub(in crate::app) fn typed_internal_step(&self, line: &str) -> Option<String> {
        let word = line.split_whitespace().next()?;
        let bare = word.trim_start_matches('\'');
        let names_step = |name: &str| {
            is_internal_step(name) || is_internal_step(name.trim_start_matches(['_', '.']))
        };
        let alias_names_step = || {
            self.resolve_alias(bare)
                .as_deref()
                .and_then(|command| command.split_whitespace().next())
                .is_some_and(names_step)
        };
        (names_step(bare) || alias_names_step()).then(|| word.to_uppercase())
    }

    /// Refuse a typed line that names an internal step, as an unknown
    /// command: the step is for the command or button that sends it.
    pub(in crate::app) fn refuse_typed_internal_step(&mut self, line: &str) -> bool {
        let Some(cmd) = self.typed_internal_step(line) else {
            return false;
        };
        self.command_line
            .push_error(crate::tf!("Unknown command: {cmd}").as_ref());
        self.stop_user_commands();
        true
    }

    fn dispatch_command_inner(&mut self, cmd: &str, source: CommandSource) -> Task<Message> {
        #[cfg(not(target_arch = "wasm32"))]
        self.finish_deferred_meshes_before(cmd);
        self.finish_drawing_views_before(cmd);
        self.try_dispatch_command(cmd, source).unwrap_or_else(|| {
            self.command_line
                .push_error(crate::tf!("Unknown command: {cmd}").as_ref());
            // The rows after it were meant as that command's answers;
            // typed as commands of their own they would do something else.
            self.stop_user_commands();
            self.finish_dispatch(cmd)
        })
    }

    /// API v15: run a picked quad item's `quadplugin:` action host-side. The
    /// pick router (`on_quad_pick`) routes the scheme here INSTEAD of the
    /// generic dispatcher: plugin quad actions are impossible by typed /
    /// automation / script input — `try_dispatch_command` answers
    /// `quadplugin:` with the ordinary unknown-command path — so this method
    /// is the only door to the pick surface. The triple resolves against the
    /// quad store (`QuadStore::resolve`, no visibility filtering; the
    /// liveness guard below is the pick path's own):
    ///
    /// - `Command(verb)` dispatches the verb exactly like a plain quad item
    ///   (the `Message::Command` path) — the review's dead-tile fix.
    /// - `Callback` publishes the owner-targeted `QuadAction` notification.
    /// - A stale/invisible triple answers like any unknown command.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn quad_plugin_action(&mut self, cmd: &str) -> Task<Message> {
        use ocs_plugin_api::dialog::QuadActionDef;

        let unknown = |app: &mut Self| {
            app.command_line
                .push_error(crate::tf!("Unknown command: {cmd}").as_ref());
            Task::none()
        };
        let Some((plugin_id, panel_id, control_id)) = crate::plugin::quad::split_action(cmd) else {
            return unknown(self);
        };
        let resolved = crate::plugin::quad::with_store(|store| {
            store.resolve(&plugin_id, &panel_id, &control_id).cloned()
        });
        match resolved {
            Some(QuadActionDef::Command(verb)) => self.update(Message::Command(verb)),
            Some(QuadActionDef::Callback) => {
                // Visibility is the enabled+alive predicate the quad build
                // applies (`panels_for_visible`): a pick that raced a plugin
                // teardown delivers nothing but the honest error.
                let visible =
                    crate::plugin::grip_points::visibility(&self.plugin_ui.disabled_plugins)(&plugin_id);
                if !visible {
                    return unknown(self);
                }
                let i = self.active_tab;
                let handles = self.tabs[i].scene.selected_handles_in_order();
                let type_keys: Vec<String> = handles
                    .iter()
                    .filter_map(|handle| {
                        self.tabs[i]
                            .scene
                            .session.document
                            .get_entity(*handle)
                            .map(|entity| {
                                crate::entities::traits::entity_type_name(entity).to_string()
                            })
                    })
                    .collect();
                // `pick_point` is context-only: the quad's hover anchor is a
                // screen position, not a world point, and no world
                // reconstruction is trivially available on this path — the
                // host-supplied zero is the honest placeholder (§4).
                crate::plugin::v4_support::publish_quad_action(
                    &plugin_id,
                    &panel_id,
                    &control_id,
                    handles,
                    type_keys,
                    [0.0; 3],
                );
                Task::none()
            }
            None => unknown(self),
        }
    }

    /// The wasm twin: no plugin surface exists, so no `quadplugin:` item can
    /// be built — a stray one answers like any unknown command.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn quad_plugin_action(&mut self, cmd: &str) -> Task<Message> {
        self.command_line
            .push_error(crate::tf!("Unknown command: {cmd}").as_ref());
        Task::none()
    }

    /// Dispatch `cmd`, or `None` when no command answers to it (nothing is
    /// reported then). A script line uses it to tell a command that took
    /// the words after it from one that did not.
    pub(in crate::app) fn try_dispatch_command(
        &mut self,
        cmd: &str,
        source: CommandSource,
    ) -> Option<Task<Message>> {
        // A plugin command runs beside the window: nothing new until it ends.
        if self.plugin_run_refuses(cmd) {
            return Some(Task::none());
        }
        // A placed declared command (stage S07): the ribbon buttons, the
        // quad entries and typed input all arrive here with the
        // `plugincommand:` scheme, and one route runs the declared command
        // through the checks the bridge run applies (identity, liveness,
        // the applies_to kinds). The scheme is matched in any letter case:
        // the command line uppercases a typed verb, and the ids ride their
        // own case-insensitive laws. No plugin surface on the web build.
        #[cfg(not(target_arch = "wasm32"))]
        if cmd.get(..crate::plugin::bindings::PLUGIN_COMMAND_PREFIX.len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(crate::plugin::bindings::PLUGIN_COMMAND_PREFIX))
        {
            return Some(self.plugin_command_ui_run(cmd));
        }
        if self.table_edit_ui.table_cell_editor.is_some()
            && self.field_dialogs.field_dialog.is_none()
            && !self.commit_table_cell_editor()
        {
            return Some(Task::none());
        }
        let i = self.active_tab;
        // Expand a command alias ("L" → "LINE") on the leading token before any
        // routing, so every path below (Start-tab gate, plugins, all dispatch
        // families, the Repeat menu) sees the canonical command. Arguments after
        // the first space are left untouched. A non-alias passes through as-is.
        // The transparent prefix of commercial solutions: `'PAN` / `'ZOOM` run in the middle
        // of another command and hand control back to it afterwards.
        let (cmd, quoted) = match cmd.trim().strip_prefix('\'') {
            Some(rest) => (rest.trim(), true),
            None => (cmd, false),
        };
        // A dispatched command starts a new undo step; a transparent one
        // belongs to the command it runs inside.
        if !quoted {
            self.tabs[i].history.begin_command_run();
        }
        self.hatch_ui.hatch_dash_start = cmd
            .split_whitespace()
            .next()
            .is_some_and(|verb| verb.trim_start_matches(['_', '.']).starts_with('-'));
        let resolved = self.resolve_alias(cmd);
        let cmd = resolved.as_deref().unwrap_or(cmd);
        // A transparent family answers before anything below can end the
        // running command.
        for family in inventory::iter::<AppTransparentFamily> {
            if let Some(task) = (family.dispatch)(self, cmd, i) {
                return Some(task);
            }
        }
        // What plugins are told ran, should it start and end before they
        // look (#4659); an internal step is part of the command that sent it.
        #[cfg(not(target_arch = "wasm32"))]
        if !quoted {
            let word = cmd.split([' ', ':']).next().unwrap_or(cmd).trim();
            let name = word.trim_start_matches(['_', '.']).to_ascii_uppercase();
            if command_names().binary_search(&name.as_str()).is_ok() {
                self.plugins.dispatched_command = Some((self.tabs[i].id, name));
            }
        }
        let verb = cmd
            .split([' ', ':'])
            .next()
            .unwrap_or(cmd)
            .trim_start_matches(['_', '.']);
        if self.prefs.block_editor.locked
            && matches!(verb, "BEDIT" | "BEDIT_BEGIN" | "BEDIT_OPEN" | "BEDIT_NEW")
        {
            self.command_line
                .push_error(crate::t!("The Block Editor is locked by BLOCKEDITLOCK.").as_ref());
            return Some(Task::none());
        }
        if cmd == "BACTIONSET" {
            if let Some(error) = self.action_set_error() {
                self.command_line.push_error(crate::t!(error).as_ref());
                return Some(Task::none());
            }
        }
        if cmd == "BASSOCIATE" {
            if let Some(error) = self.action_association_error() {
                self.command_line.push_error(crate::t!(error).as_ref());
                return Some(Task::none());
            }
        }
        if cmd == "BACTIONBAR" || cmd.starts_with("BACTIONBAR ") {
            if let Some(error) = self.action_bar_error() {
                self.command_line.push_error(crate::t!(error).as_ref());
                return Some(Task::none());
            }
        }
        if self.prefs.block_editor.action_bars
            && self.tabs[i].active_block_edit_session().is_some()
            && matches!(verb, "BACTIONSET" | "BASSOCIATE" | "BLOOKUPTABLE")
        {
            self.command_line.push_error(
                crate::t!("Use the action bar to edit this action, or set BACTIONBARMODE to 0.")
                    .as_ref(),
            );
            return Some(Task::none());
        }
        if matches!(
            cmd.split(' ').next(),
            Some("BACTION" | "BACTIONTOOL" | "BARRAY")
        ) {
            let args = if cmd == "BARRAY" || cmd.starts_with("BARRAY ") {
                "ARRAY"
            } else {
                cmd.split_once(' ').map_or("", |(_, a)| a.trim())
            };
            if crate::app::block_actions::lookup_action_arg(args) {
                if let Some(error) = self.lookup_table_error() {
                    self.command_line.push_error(crate::t!(error).as_ref());
                    return Some(Task::none());
                }
            } else {
                if !args.is_empty() && crate::scene::block_actions::Kind::parse(args).is_none() {
                    self.command_line.push_error(
                        crate::t!(
                            "Supported actions: Move, Scale, Stretch, Polar Stretch, Rotate, Flip, Array, Lookup."
                        )
                        .as_ref(),
                    );
                    return Some(Task::none());
                }
                if let Some(error) =
                    self.action_error(crate::scene::block_actions::Kind::parse(args))
                {
                    self.command_line.push_error(crate::t!(error).as_ref());
                    return Some(Task::none());
                }
            }
        }
        if cmd == "BPARAMETER" || cmd.starts_with("BPARAMETER ") {
            if let Some(error) =
                self.parameter_placement_error(cmd.strip_prefix("BPARAMETER").unwrap().trim())
            {
                self.command_line.push_error(crate::t!(error).as_ref());
                return Some(Task::none());
            }
        }
        if cmd == "BLOOKUPTABLE" || cmd.starts_with("BLOOKUPTABLE ") {
            if let Some(error) = self.lookup_table_error() {
                self.command_line.push_error(crate::t!(error).as_ref());
                return Some(Task::none());
            }
        }
        if cmd == "BTABLE" || cmd == "BPROPERTIESTABLE" || cmd.starts_with("BPROPERTIESTABLE ") {
            if let Some(error) = self.properties_table_error() {
                self.command_line.push_error(crate::t!(error).as_ref());
                return Some(Task::none());
            }
        }
        if matches!(cmd, "RESETBLOCK" | "RESETBLOCK APPLY")
            && self.tabs[i].active_block_edit_session().is_some()
        {
            self.command_line.push_error(
                crate::t!("RESETBLOCK is not available inside the Block Editor.").as_ref(),
            );
            return Some(Task::none());
        }
        if self.tabs[i].block_test.is_some() {
            let name = cmd.split([' ', ':']).next().unwrap_or(cmd);
            if matches!(
                name,
                "BEDIT"
                    | "BEDIT_BEGIN"
                    | "BEDIT_OPEN"
                    | "REFEDIT"
                    | "REFEDIT_BEGIN"
                    | "BSAVE"
                    | "BSAVEAS"
                    | "BSAVEFILE"
                    | "SAVE"
                    | "QSAVE"
                    | "SAVEAS"
                    | "SAVEALL"
                    | "WBLOCK"
                    | "EXPORT"
                    | "ETRANSMIT"
                    | "ARCHIVE"
            ) {
                self.command_line.push_error(
                    crate::t!("Close Test Block before saving or opening another block editor.")
                        .as_ref(),
                );
                return Some(Task::none());
            }
        }
        // V7 (reference check): inside a block editor session a set of
        // commands is refused outright. The hook sits after alias resolution
        // and before the transparent split and the running-command teardown,
        // so a rejected command leaves whatever is running untouched.
        if self.tabs[i].active_block_edit.is_some() {
            let name = cmd.split([' ', ':']).next().unwrap_or(cmd);
            if matches!(
                name,
                "LAYOUT"
                    | "-LAYOUT"
                    | "-PURGE"
                    | "-RENAME"
                    | "-PLOT"
                    | "VPORTS"
                    | "MVIEW"
                    | "PLANSHEETS"
                    | "-PLANSHEETS"
                    | "WBLOCK"
                    | "PURGE"
                    | "RENAME"
                    | "REFEDIT"
                    | "REFEDIT_BEGIN"
                    | "PLOT"
            ) {
                self.command_line.push_error(
                    crate::tf!("{} command not allowed in block editor", name).as_ref(),
                );
                return Some(Task::none());
            }
        }
        if is_spacemouse_command(cmd) {
            return Some(self.run_action(cmd));
        }
        // A drafting aid only flips a flag, so it must not disturb whatever is
        // already running: pressing F8 partway through a LINE means "constrain
        // the rest of this line", not "abandon it". Everything below tears the
        // running command down, so a transparent one skips straight past it.
        // (#677) A quoted navigation command does the same; an interactive
        // one (ZOOM Window) parks the running command and resumes it when the
        // zoom ends, as does a ZOOM the zoom prompt itself hands off to.
        // 'FILTER and 'QSELECT work for the command asking for objects; they
        // park it and hand it what they find (#2611).
        if quoted && matches!(cmd, "FILTER" | "QSELECT") {
            return Some(self.start_transparent_select(i, cmd));
        }
        let transparent = is_transparent(cmd)
            || (cmd == "PARAMETERS" && self.tabs[i].active_block_edit_session().is_some())
            || (quoted && (is_transparent_capable(cmd) || cmd == "SPACETRANS"))
            || (self.tabs[i].transparent_resume && cmd.starts_with("ZOOM"));
        if transparent {
            if (zoom_prompts(cmd) || cmd == "SPACETRANS") && self.tabs[i].active_cmd.is_some() {
                // One command waits at a time: parking this one too would
                // drop the one already waiting.
                if self.tabs[i].suspended_cmd.is_some() {
                    self.command_line.push_error(
                        crate::tf!("'{} cannot run while another command is waiting.", cmd)
                            .as_ref(),
                    );
                    return Some(Task::none());
                }
                self.tabs[i].suspended_cmd = self.tabs[i].active_cmd.take();
                self.tabs[i].transparent_resume = true;
                self.tabs[i].scene.clear_preview_wire();
            }
            let task = self.dispatch_families(cmd, i).unwrap_or_else(Task::none);
            // A one-shot zoom is over already — resume straight away.
            self.resume_transparent_parent(i);
            return Some(task);
        }
        // A walk is only a temporary hide, and these commands take ownership of
        // layer visibility from here on: starting one puts the drawing back
        // first, so the override never swallows the result it is hiding.
        if self.tabs[i].layer_walk.is_some() && Self::layer_walk_conflicts_with(cmd) {
            self.abandon_layer_walk_on(i);
        }
        // A new command abandons any grip edit and its numeric input.
        let had_pending_grip_input = self.grip_edit.grip_pending.take().is_some();
        let had_active_grip = self.cancel_active_grip_edit();
        if had_pending_grip_input || had_active_grip {
            self.command_line.input.clear();
        }
        // Starting a command closes any open ribbon dropdown (e.g. a style
        // combo left open) so it does not stay stuck behind the new tool.
        self.ribbon.close_dropdown();
        // Selection keywords last only for the round that asked for them: a
        // Remove or a fixed Window sense must not quietly still be in force
        // when the next command asks for objects. (#596)
        self.selection_ui.select_remove_mode = false;
        self.selection_ui.selection_named_set_pending = false;
        crate::modules::draw::select::set_remove_mode(false);
        {
            let mut selection = self.tabs[i].scene.selection.borrow_mut();
            // Cancel the active selection gesture before the new command starts.
            selection.clear_left_selection_gesture();
        }
        // Cancel any running command before starting a new one.
        if self.tabs[i].active_cmd.is_some() {
            if self.tabs[i].pending_parameter_set_follow_up.is_some()
                || self.tabs[i].pending_xy_box_set.is_some()
                || self.tabs[i].pending_action_pair.is_some()
            {
                self.rollback_cancelled_parameter_set();
            }
            self.tabs[i].pending_parameter_set_follow_up = None;
            self.tabs[i].pending_xy_box_set = None;
            self.tabs[i].pending_action_pair = None;
            self.tabs[i].scene.clear_preview_wire();
            self.tabs[i].active_cmd = None;
            // Interrupting an ADDSELECTED draw with another command reverts its
            // template-property override too (#239).
            self.restore_add_selected_defaults();
        }
        self.reset_command_start_state(i);

        if let Some(rows) = self.user_command_rows(cmd) {
            return Some(self.run_user_command(cmd, rows));
        }

        if let Some(path_str) = cmd.strip_prefix("OPEN_RECENT:") {
            let path = PathBuf::from(path_str);
            let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            return Some(Task::done(Message::FileOpen(FileOpenMsg::OpenPathPicked(Some((path, size))))));
        }

        // The Start (welcome) tab has no drawing to act on, so a drawing
        // command would silently do nothing. Allow only the commands that
        // make sense there (create / open a document, or quit) and tell the
        // user otherwise instead of running a no-op. See #96.
        // Anything that acts on the application rather than a drawing belongs
        // here: document lifecycle, the links, and the app-wide configuration
        // editors (shortcuts, aliases) — none of them read the scene. This is
        // the single place that decides; `on_ribbon_tool_click` defers to it
        // rather than keeping a second, blunter copy (#388, #389).
        if self.tabs[i].is_start && !start_allowed(strip_command_prefixes(cmd).unwrap_or(cmd)) {
            // An error: a script or a program that sent the command has to
            // learn that it did not run.
            self.command_line.push_error(
                crate::t!("No drawing open. Use NEW or OPEN to start a drawing.").as_ref(),
            );
            return Some(Task::none());
        }

        // Light the ribbon button of the command now starting, however it was
        // started (typed, alias, shortcut, Repeat), so the user sees where it
        // lives. A transparent command returned above and leaves the running
        // command's highlight alone.
        self.ribbon
            .show_command(strip_command_prefixes(cmd).unwrap_or(cmd));

        // A plugin command draws one frame first, naming it, then runs beside
        // the window where it can (#3650).
        let frame_drawn = self.plugins.plugin_frame_drawn;
        if !self.plugin_ui.suppress_plugin_dispatch {
            if let Some(task) = self.defer_plugin_line(cmd, || {
                super::plugin_frame::Resume::Command(cmd.to_string())
            }) {
                return Some(task);
            }
            if let Some(task) = self.begin_plugin_run(i, cmd, frame_drawn) {
                self.tabs[i].remember_command(cmd);
                self.command_line.record_recent(cmd);
                return Some(task);
            }
        }
        if !self.plugin_ui.suppress_plugin_dispatch && crate::plugin::try_dispatch(self, i, cmd) {
            // try_dispatch returns true for both finished commands and interactive
            // commands that it just installed. If no command is now active, the
            // tool was a one-shot and we must turn the ribbon highlight off here —
            // normally apply_cmd_result does that, but plugin dispatch can return
            // without producing a CmdResult.
            self.tabs[i].remember_command(cmd);
            self.command_line.record_recent(cmd);
            if self.tabs[i].active_cmd.is_none() {
                self.ribbon.deactivate_tool();
            }
            return Some(self.finish_dispatch(cmd));
        }

        // Direct plugin panel toggle command matching
        let cmd_upper = cmd.trim().to_uppercase();
        let stripped_cmd = cmd_upper.replace([' ', '_', '-'], "");
        // A panel answers to its name, but a name never takes a command over: a
        // panel called "Save as" would leave SAVEAS without a way to save.
        let is_a_command = command_names()
            .iter()
            .any(|name| name.replace(['_', '-'], "") == stripped_cmd);
        let panel_match = self.plugin_panels.iter().find_map(|(id, state)| {
            let matches_cmd = state
                .def
                .command
                .as_deref()
                .map(|c| {
                    let cu = c.to_uppercase();
                    cu == cmd_upper || cu.replace([' ', '_', '-'], "") == stripped_cmd
                })
                .unwrap_or(false);
            let matches_id = {
                let id_u = id.to_uppercase();
                id_u == cmd_upper || id_u.replace([' ', '_', '-'], "") == stripped_cmd
            };
            let matches_title = {
                let tu = state.def.title.to_uppercase();
                tu == cmd_upper || tu.replace([' ', '_', '-'], "") == stripped_cmd
            };
            if matches_cmd || !is_a_command && (matches_id || matches_title) {
                Some((id.clone(), state.def.title.clone()))
            } else {
                None
            }
        });
        if let Some((panel_id, title)) = panel_match {
            #[cfg(not(target_arch = "wasm32"))]
            {
                use ocs_plugin_api::host::HostApi;
                let mut host = crate::app::plugin_host::HostSession::new(self, i);
                let toggled = host.toggle_panel(&panel_id, None);
                if toggled {
                    self.command_line
                        .push_info(&format!("{title} palette toggled."));
                    self.tabs[i].remember_command(cmd);
                    self.command_line.record_recent(cmd);
                    return Some(self.finish_dispatch(cmd));
                }
            }
            #[cfg(target_arch = "wasm32")]
            {
                let _ = (panel_id, title);
            }
        }

        // Command families are dispatched in source order (see
        // `dispatch_families`); the first whose `match` arm matches handles it.
        let tab_id = self.tabs[i].id;
        if let Some(t) = self.dispatch_families(cmd, i) {
            // A command resolved — record it for the right-click Repeat menu so
            // commands from every source (command line, ribbon, context menu,
            // shortcuts) appear there, not only typed ones. Recorded after
            // resolution so a partial verb completed via the suggestion
            // fallback (`BAC`) stores the real command (`BACKGROUND`).
            self.command_line.record_recent(cmd);
            // Enter repeats a user's command that ended at once too (`U`,
            // #5934), in the drawing it was given in: CLOSE leaves another.
            if source != CommandSource::Program
                && self.tabs.get(i).is_some_and(|tab| tab.id == tab_id)
            {
                self.tabs[i].remember_command(cmd);
            }
            return Some(t);
        }

        // Scripts and typed input may carry the international (`_`) and
        // built-in (`.`) name prefixes (`_LINE`, `._LINE`). Ribbon tools
        // dispatch internal names that start with `_` themselves
        // (`_PCCROPPOLY`), so a name is tried as written first and loses its
        // prefixes only when nothing handles it.
        if let Some(bare) = strip_command_prefixes(cmd) {
            return self.try_dispatch_command(bare, source);
        }

        // No family matched. From the interactive command line, run the
        // closest autocomplete suggestion instead of erroring, so a partial
        // command completes on Enter (`BAC` → `BACKGROUND`). The verb's own
        // input was already cleared, so rank against `cmd` directly.
        if source == CommandSource::Typed {
            if let Some(top) = self.command_line.ranked(cmd).into_iter().next()
            {
                if !top.eq_ignore_ascii_case(cmd) {
                    return self.try_dispatch_command(&top, CommandSource::User);
                }
            }
        }
        None
    }

    /// Try each command family in source order, returning the first that
    /// handles `cmd`, or `None` when none match. Each family returns
    /// `Some(task)` for an arm it owns (early-returning or falling through to
    /// `finish_dispatch`), or `None` to defer to the next — equivalent to one
    /// sequential `match` over all arms.
    pub(in crate::app) fn dispatch_families(&mut self, cmd: &str, i: usize) -> Option<Task<Message>> {
        // A new command's first point has no name asked yet.
        self.point_ui.point_name = Default::default();
        // Commands started by their name alone (crate::command::CommandStart).
        if let Some(start) = crate::command::command_start(cmd) {
            let command = (start.start)();
            self.command_line.push_info(&command.prompt());
            self.tabs[i].active_cmd = Some(command);
            return Some(self.finish_dispatch(cmd));
        }
        // Application commands registered by name (`AppCommandStart`). A
        // start that answers `None` leaves the command to the families.
        if let Some(start) = inventory::iter::<AppCommandStart>
            .into_iter()
            .find(|start| start.names.contains(&cmd))
        {
            if let Some(task) = (start.start)(self, cmd, i) {
                return Some(task);
            }
        }
        // Application commands that take their arguments on the line
        // (`AppCommandPrefix`); the longest registered prefix wins.
        if let Some(start) = inventory::iter::<AppCommandPrefix>
            .into_iter()
            .filter(|start| cmd.starts_with(start.prefix))
            .max_by_key(|start| start.prefix.len())
        {
            if let Some(task) = (start.start)(self, cmd, i) {
                return Some(task);
            }
        }
        // Application commands recognised by a test of their own.
        for start in inventory::iter::<AppCommandMatch> {
            if (start.matches)(cmd) {
                if let Some(task) = (start.start)(self, cmd, i) {
                    return Some(task);
                }
            }
        }
        // The families, in their registered order: handlers that read the
        // command text themselves (a verb and its words, a variable of their
        // own), the system variables last.
        for family in families() {
            if let Some(task) = (family.dispatch)(self, cmd, i) {
                return Some(task);
            }
        }
        None
    }

    /// Shared tail run after a `dispatch_*` family handler whose matched arm
    /// did not early-return. Focuses the command line whenever a command just
    /// became active.
    pub(crate) fn finish_dispatch(&mut self, cmd: &str) -> Task<Message> {
        crate::ui::ribbon::keytip_note_command_finished();
        let i = self.active_tab;
        if self.tabs[i].active_cmd.is_some() {
            self.tabs[i].remember_command(cmd);
            self.sync_dyn_fields();
            self.focus_cmd_input()
        } else {
            Task::none()
        }
    }
}

/// Who gave a command. Enter repeats only what the user gave.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::app) enum CommandSource {
    /// The program itself: a step or a follow-up of another command.
    Program,
    /// The user, by its whole name: a suggestion or a ribbon button.
    User,
    /// The user, on the command line: a name no command answers to runs the
    /// closest suggestion.
    Typed,
}

/// The command a line starts, in capitals and without its prefixes (`_`, `.`, `-`, `+`).
pub(in crate::app) fn command_word(line: &str) -> String {
    line.trim()
        .trim_start_matches(['_', '.', '-', '+'])
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase()
}

/// Commands that toggle a drafting aid and nothing else.
///
/// They are reachable from a function key, and a function key gets pressed
/// mid-command — that is the point of it. Running them through the ordinary
/// path cancelled the active command, cleared its preview and dropped its base
/// point, so F8 during a MOVE both ended the move and made the dragged ghost
/// vanish. Nothing here starts a command, opens a document or reads geometry,
/// so there is nothing for the teardown to protect. (#677)
impl OpenCADStudio {
    /// Whether `line` (`'ZOOM`), typed at the prompt of a running command,
    /// names one that leaves it running. Text a step asks for is text.
    pub(in crate::app) fn runs_inside_a_command(&self, line: &str) -> bool {
        let reads_text = self.tabs[self.active_tab].active_cmd.as_ref().is_some_and(|command| command.is_free_text_step());
        let Some(name) = line.strip_prefix('\'').filter(|_| !reads_text) else {
            return false;
        };
        let name = name.split(' ').next().unwrap_or(name).trim_start_matches(['_', '.']).to_ascii_uppercase();
        let name = self.resolve_alias(&name).unwrap_or(name);
        is_transparent_capable(&name) || matches!(name.as_str(), "ACTRECORD" | "ACTSTOP" | "ACTUSERINPUT")
    }
}

/// Commands that may run transparently (`'PAN`, `'ZOOM …`): the navigation
/// set, which never edits the drawing.
fn is_transparent_capable(cmd: &str) -> bool {
    cmd == "PAN"
        || cmd == "ZOOM"
        || cmd.starts_with("ZOOM ")
        || matches!(
            cmd,
            "ZW" | "ZE" | "ZA" | "ZP" | "ZN" | "ZI" | "ZO" | "ZD" | "ZEA" | "ZOBJ"
        )
}

/// ZOOM forms that install an interactive prompt (window corners, object
/// pick) and so need the running command parked while they last.
fn zoom_prompts(cmd: &str) -> bool {
    matches!(
        cmd,
        "ZOOM" | "ZOOM WINDOW" | "ZOOM W" | "ZW" | "ZOOM OBJECT" | "ZOOM O" | "ZOBJ"
    )
}

pub fn is_transparent(cmd: &str) -> bool {
    is_spacemouse_command(cmd)
        || matches!(
            cmd,
            "ORTHO"
                | "GRID"
                | "SNAP"
                | "POLAR"
                | "OSNAP"
                | "SNAPMENU"
                | "DSETTINGS"
                | "DRAFTINGSETTINGS"
                | "BAUTHORPALETTE"
                | "BAUTHORPALETTECLOSE"
                | "BPARAMETERS"
                | "BPARAMETERSCLOSE"
                | "PARAMETERSCLOSE"
                | "TOOLPALETTES"
                | "TOOLPALETTESCLOSE"
                | "TP"
                | "QUICKPROPERTIES"
                // Help about the running command must not end it.
                | "HELP"
        )
}

fn is_spacemouse_command(cmd: &str) -> bool {
    matches!(
        cmd,
        "SPACEMOUSE"
            | "SPACEMOUSEPAUSE"
            | "SPACEMOUSEPAN"
            | "SPACEMOUSEPANZOOM"
            | "SPACEMOUSEAUTO"
            | "SPACEMOUSE3D"
    )
}

/// Whether `cmd` makes sense on the Start (welcome) tab — document lifecycle,
/// links, and app-wide configuration; nothing that reads the scene. Single
/// source of truth: the dispatch gate refuses everything else, and the ribbon
/// dims the tools this rejects.
pub fn start_allowed(cmd: &str) -> bool {
    // A batch script starts from no drawing: it sets FILEDIA / SDI and
    // opens the drawings it works on by path, and EXIT answers its save
    // questions from any tab.
    let verb = cmd.split_whitespace().next().unwrap_or("");
    // A sheet list PUBLISH opens the drawings it names; PUBLISHNEXT is its
    // step between two of them.
    let sheet_list = verb == "PUBLISHNEXT"
        || matches!(verb, "PUBLISH" | "-PUBLISH")
            && cmd
                .trim_end()
                .trim_end_matches('"')
                .to_ascii_lowercase()
                .ends_with(".style_dialogs.dsd");
    is_spacemouse_command(cmd)
        || sheet_list
        || matches!(verb, "OPEN" | "SCRIPT" | "SCR" | "FILEDIA" | "SDI" | "EXIT")
        // They read files by name and leave the open drawings alone.
        || matches!(
            verb,
            "RECOVER" | "RECOVERALL" | "WHOHAS" | "DWGCONVERT" | "-DWGCONVERT" | "DWGCONVERTSTEP"
        )
        // A setting of the program.
        || matches!(verb, "PLOTSTAMP" | "-PLOTSTAMP")
        || matches!(
            cmd,
            "NEW"
            | "QNEW"
            | "OPEN"
            | "EXIT"
            | "QUIT"
            | "REPORT"
            | "CHANGELOG"
            | "ABOUT"
            | "PLUGINS"
            | "PLUGINMANAGER"
            | "APPLOAD"
            | "DONATE"
            | "WEBVERSION"
            | "HELP"
            | "PERF"
            | "CUI"
            | "ALIASEDIT"
            | "CUILOAD"
            | "CUIUNLOAD"
            | "CUIEXPORT"
            | "CUIIMPORT"
            // The start page already offers Options as a button, so the
            // command that opens the same dialog belongs here too.
            | "OPTIONS"
            | "OP"
            // The popover is reachable from the title bar on the Start tab
            // too.
            | "INTERFACESETTINGS"
        )
}

// ── Autocomplete registry — one-shot commands ──────────────────────────────
// These commands dispatch a single action (file ops, view, layer/style
// managers, undo/redo, …) rather than installing an interactive `CadCommand`,
// so they have no module of their own to register from. They are surfaced for
// command-line autocomplete here. Internal dispatch tokens that the user never
// types (REFEDIT_BEGIN, REFCLOSE_SAVE, REFCLOSE_DISCARD) are intentionally
// excluded.
inventory::submit!(crate::command::CommandRegistration {
    names: &[
        // Drafting-aid / display toggles + customization entry points wired in the
        // dispatch families (no interactive command module of their own).
        "ALIASEDIT",
        // Dispatched commands that the alias file names (#2452).
        "CTABLESTYLE",
        "HPNAME",
        "HPSCALE",
        "HPANG",
        "MODEMACRO",
        "SELHANDLES",
        "SELH",
        // Implemented command-line block forms must also validate in ALIASEDIT.
        "-BLOCK",
        "-BMAKE",
        "-WBLOCK",
        "-WB",
        "-ATTEDIT",
        // Redefine a block's attribute definitions from an existing reference.
        "ATTREDEF",
        // Retarget every reference of one block to another definition.
        "BLOCKREPLACE",
        // Script forms of the table commands.
        "-LAYER",
        "-LINETYPE",
        "-PURGE",
        "-OVERKILL",
        "-STYLE",
        "-RENAME",
        "-DIMSTYLE",
        "-LAYOUT",
        "LAYOUT",
        "-PLOT",
        "CLEANSCREEN",
        "CUI",
        "DSETTINGS",
        "DRAFTINGSETTINGS",
        "PARAMETERS",
        "PARAMETERSCLOSE",
        "TOOLPALETTES",
        "TOOLPALETTESCLOSE",
        "BTABLE",
        "GRID",
        "GRAPHICATTRIBUTES",
        "ISODRAFT",
        "ISOPLANE",
        "OSNAP",
        "SNAPMENU",
        "POLAR",
        "QUICKPROPERTIES",
        "SNAP",
        "OPTIONS",
        "OP",
        "SYNCPVIEWPORTS",
        "VPSYNC",
        // Viewport-arrangement shortcuts (delegate to VPORTS configurations).
        "CASCADE",
        "HORIZONTAL",
        "VERTICAL",
        "VPJOIN",
        // Standard aliases for existing commands.
        "BMAKE",
        "EXPORTPDF",
        "EXPORTSVG",
        "EXPORTDWF",
        "PRINTALL",
        "PUBLISH",
        "MULTIPLOT",
        "DDIM",
        // Inquiry: list the whole drawing database.
        "DBLIST",
        // Layer management.
        "LAYDEL",
        "LAYTRANS",
        "DWGUNITS",
        "GEOGRAPHICLOCATION",
        "GEOMAP",
        "LAYMRG",
        "LAYERSTATE",
        "LAS",
        "LMAN",
        // 3D move (same operation as MOVE, which already works in 3D).
        "3DMOVE",
        // Quick leader (same as LEADER).
        "QLEADER",
        // Restore the last-erased objects.
        "OOPS",
        // Repeat the next command until it is cancelled.
        "MULTIPLE",
        // Plan (top) view.
        "PICKADD",
        "PICKAUTO",
        "PICKDRAG",
        "PICKFIRST",
        "SCALEPICKMODE",
        "PLAN",
        // Current object colour (CECOLOR).
        "COLOR",
        "COLOUR",
        "CECOLOR",
        "CETRANSPARENCY",
        "DDCOLOR",
        "BYLAYER",
        // Synchronise block attributes.
        "ATTSYNC",
        // Drawing units picker.
        "UNITS",
        "UN",
        "DDUNITS",
        // Visual styles (mapped to the wireframe / shaded view).
        "VSCURRENT",
        "SHADEMODE",
        // Raster image brightness / contrast / fade.
        "ADJUST",
        // Block list + block-attribute list (command-line forms).
        "BLOCKPALETTE",
        "BLOCKSPALETTE",
        "BLOCKSPALETTECLOSE",
        "-INSERT",
        "BLOCKMRULIST",
        "BLOCKREDEFINEMODE",
        "BLOCKNAVIGATE",
        "BLOCKSTATE",
        "EXPLMODE",
        "INSNAME",
        "ATTMAN",
        "BATTMAN",
        "-BEDIT",
        "INSBASE",
        // Drawing-content overview.
        "ADCENTER",
        "CONTENTBROWSER",
        "ADC",
        // Annotation scale.
        "ANNOSCALE",
        "CANNOSCALE",
        "ANNOALLVISIBLE",
        "ANNOAUTOSCALE",
        "ANNOUPDATE",
        "SCALELISTEDIT",
        "OBJECTSCALE",
        "ANNORESET",
        // Import CSV into a table + LandXML survey points.
        "DATALINK",
        "DATALINKUPDATE",
        "LANDXMLIMPORT",
        // Keyboard-shortcut (CUI) export / import.
        "CUIEXPORT",
        "CUIIMPORT",
        "CUILOAD",
        "CUIUNLOAD",
        // Save every open drawing.
        "SAVEALL",
        // Draw-order: all text/dims to front or back; hatches to back.
        "TEXTTOFRONT",
        "TEXTTOBACK",
        "HATCHTOBACK",
        "HB",
        // Criteria-based selection (same as QSELECT) + copy with picked base.
        "FILTER",
        "FI",
        "COPYBASE",
        // Change justification of selected text/mtext.
        "JUSTIFYTEXT",
        // Command-line arithmetic calculator.
        "CAL",
        // Text tools: case, mask, width fit, sequential numbering, arc layout.
        "TCASE",
        "TCIRCLE",
        "TEXTMASK",
        "TEXTFIT",
        "TEXTFILL",
        "TCOUNT",
        "ARCTEXT",
        // Jogged radius dimension.
        "DIMJOGGED",
        "DJO",
        "DIMJOG",
        // Mark objects annotative.
        "OBJECTSCALE",
        // Copy nested objects out of a block.
        "NCOPY",
        "NCOPYALL",
        // Close tab, hidden-line / visual styles, calculator, hyperlink.
        "CLOSE",
        "CLOSEALL",
        "HIDE",
        "HI",
        "VISUALSTYLES",
        "QUICKCALC",
        "QC",
        "ASSISTANT",
        "COMMANDHISTORY",
        "TEXTSCR",
        "HYPERLINK",
        "XOPEN",
        "REGION",
        "REG",
        // Redraw / regenerate the display caches.
        "REDRAW",
        "REDRAWALL",
        "REGEN",
        "REGENALL",
        "ARCHIVE",
        "ETRANSMIT",
        "FLATSHOT",
        "CONVTOSURFACE",
        // Slice/section + interference + press-pull/thicken + 3D transforms + wall/pyramid.
        "SLICE",
        "SL",
        "INTERFERE",
        "INF",
        "SECTIONCULL",
        "PRESSPULL",
        "THICKEN",
        "3DROTATE",
        "ROTATE3D",
        "POLYSOLID",
        "3DMIRROR",
        "MIRROR3D",
        "3DALIGN",
        "ALIGN3D",
        "SECTION",
        "SECTIONPLANE",
        "PYRAMID",
        "PYR",
        "SPLINEFIT",
        "FITSPLINE",
        // System variables (typeable directly).
        "MIRRTEXT",
        "PERSPECTIVE",
        "GRIDMODE",
        "GRIDUNIT",
        "SNAPMODE",
        "SNAPUNIT",
        "SNAPTYPE",
        "SNAPISOPAIR",
        "POLARANG",
        "POLARMODE",
        "FACETRES",
        "QPMODE",
        "QPLOCATION",
        "ZOOMWHEEL",
        "PLANLOCK",
        "LINETYPE3DPLINE",
        "LWDEFAULT",
        "REBUILD2DCV",
        "REBUILD2DDEGREE",
        "REBUILD2DOPTION",
        "MBUTTONPAN",
        "ZOOMFACTOR",
        "SHORTCUTMENU",
        "SHORTCUTMENUDURATION",
        // Quad cursor menu (F12 / status-bar QUAD field, docs/quad-menu.md
        // §3.7): the sysvars reflect the three persisted quad settings.
        "QUAD",
        "QUADWIDTH",
        "QUADCOMMANDLAUNCH",
        "CURSORSIZE",
        "LINESMOOTHING",
        "PICKBOX",
        "APERTURE",
        "CURSORTYPE",
        "SNAPANG",
        "ATTREQ",
        "ATTDIA",
        "DIMASSOC",
        "ANGBASE",
        "ANGDIR",
        "REGENMODE",
        "BLIPMODE",
        "SPLFRAME",
        "CAMERADISPLAY",
        "DELOBJ",
        "PLINEGEN",
        "PSLTSCALE",
        "MSLTSCALE",
        "LOGFILEMODE",
        "LOGFILEON",
        "LOGFILEOFF",
        "LOGFILEPATH",
        "SAVEFILEPATH",
        // Plot preferences and the current-layout variables (commands/plotvars.rs).
        "PLOTOFFSET",
        "PAPERUPDATE",
        "PLOTROTMODE",
        "PLOTTRANSPARENCYOVERRIDE",
        "BACKGROUNDPLOT",
        "CTAB",
        "TILEMODE",
        "CVPORT",
        "PSETUPIN",
        "-PSETUPIN",
        "DISPSILH",
        "WORLDVIEW",
        "LIMCHECK",
        "DRAGMODE",
        "LUNITS",
        "LUPREC",
        "AUNITS",
        "AUPREC",
        "UNITMODE",
        "MEASUREMENT",
        "THICKNESS",
        "ELEVATION",
        "INSUNITS",
        "INSUNITSDEFSOURCE",
        "INSUNITSDEFTARGET",
        "SPLINETYPE",
        "ISOLINES",
        "DIMASO",
        "DIMSHO",
        "QTEXTMODE",
        "PLIMCHECK",
        "VISRETAIN",
        "USRTIMER",
        "ATTMODE",
        "COORDS",
        "OSMODE",
        "PICKSTYLE",
        "SPLINESEGS",
        "SURFU",
        "SURFV",
        "SURFTYPE",
        "SHADEDGE",
        "MAXACTVP",
        "CMLJUST",
        "CMLSCALE",
        "CMLSTYLE",
        "TEXTQLTY",
        "SORTENTS",
        "FRAME",
        "IMAGEFRAME",
        "PDFFRAME",
        "DWFFRAME",
        "DGNFRAME",
        "PDFOSNAP",
        "UOSNAP",
        "FIELDDISPLAY",
        "FILEDIA",
        "SDI",
        "TRIMEXTENDMODE",
        "REVCLOUDCREATEMODE",
        "REVCLOUDARCVARIANCE",
        "REVCLOUDGRIPS",
        "GROUPDISPLAYMODE",
        "OFFSETGAPTYPE",
        "MEASUREMODE",
        "MATCHMODE",
        "REVCLOUDAPPROXARCLEN",
        "PELLIPSE",
        "SELECTIONCYCLING",
        "SELECTIONMODES",
        "VPCONTROL",
        "OSNAPZ",
        "OSOPTIONS",
        "GEOMARKERVISIBILITY",
        "PROJMODE",
        "DYNDIGRIP",
        "DYNDIVIS",
        "SELECTSIMILARMODE",
        "UCSDETECT",
        "SURFACEASSOCIATIVITY",
        "DGNIMPORTMODE",
        "LAYOUTCREATEVIEWPORT",
        "PICKLOCKED",
        "TXT2MTXTCOMBINEMTEXT",
        "TXT2MTXTTEXTORDER",
        "TXT2MTXTWORDWRAP",
        "TXT2MTXTLINESPACING",
        "FIELDEVAL",
        "DXEVAL",
        "PDFIMPORTMODE",
        "PDFIMPORTFILTER",
        "PDFIMPORTLAYERS",
        "PDFIMPORTIMAGEPATH",
        "PDFSHXLAYER",
        "PDFSHXBESTFONT",
        "PDFSHXTEXTSETTINGS",
        "XDWGFADECTL",
        "LAYLOCKFADECTL",
        "POINTCLOUDCLIPFRAME",
        "POINTCLOUDDENSITY",
        "POINTCLOUDPOINTSIZE",
        "POINTCLOUDLOCK",
        "POINTCLOUDAUTOUPDATE",
        "POINTCLOUDBOUNDARY",
        "POINTCLOUDRTDENSITY",
        "POINTCLOUDLOD",
        "POINTCLOUDPOINTMAX",
        "POINTCLOUDVISRETAIN",
        "POINTCLOUDSHADING",
        "POINTCLOUDCACHESIZE",
        "POINTCLOUD2DVSDISPLAY",
        "POINTCLOUDLIGHTING",
        "POINTCLOUDLIGHTSOURCE",
        "POINTCLOUDPOINTMAXLEGACY",
        "XCLIPFRAME",
        "WIPEOUTFRAME",
        "ATTMODE0",
        "ATTMODE1",
        "ATTMODE2",
        "FRAMES0",
        "FRAMES1",
        "FRAMES3",
        "FRAMES2",
        "UOSNAP0",
        "UOSNAP1",
        "HALOGAP",
        "TRACEWID",
        "SKETCHINC",
        "SKPOLY",
        "SKTOLERANCE",
        "CLIPROMPTLINES",
        "COMMANDLINEFADETIME",
        "COMMANDLINEOPACITY",
        "NAVVCUBEOPACITY",
        "NAVVCUBEORIENT",
        "MENUBAR",
        "STATUSBAR",
        "TOOLBUTTONSIZE",
        "LOCKUI",
        "WSAUTOSAVE",
        "INTERFACESETTINGS",
        "RIBBON",
        "RIBBONCLOSE",
        "TOOLBAR",
        "-TOOLBAR",
        "WSCURRENT",
        "WSSAVE",
        "WSSETTINGS",
        "WORKSPACE",
        "COMMANDLINE",
        "COMMANDLINEHIDE",
        "COMMANDLINETOGGLE",
        "COLORTHEME",
        "SELECTIONAREA",
        "SELECTIONAREAOPACITY",
        "VPHIGHLIGHT",
        "VPHIGHLIGHTOPACITY",
        "SELECTIONEFFECT",
        "SELECTIONEFFECTCOLOR",
        "VSEDGECOLOR",
        "VSEDGESMOOTH",
        "VSOCCLUDEDEDGES",
        "COMPARECOLORADDED",
        "COMPARECOLORREMOVED",
        "COMPARECOLORMODIFIED",
        "COMPARETOLERANCE",
        "HPDLGMODE",
        "WINDOWSAREACOLOR",
        "WINDOWAREACOLOR",
        "CROSSINGAREACOLOR",
        "ROLLOVEROPACITY",
        "ROLLOVERPARAMS",
        "ROLLOVERSELECTIONSET",
        "ROLLOVERTIPS",
        "SELECTIONPREVIEW",
        "SELECTIONPREVIEWLIMIT",
        "PREVIEWFILTER",
        "BINDTYPE",
        "GRIPSIZE",
        "GRIPCOLOR",
        "GRIPHOT",
        "GRIPHOVER",
        "GRIPOBJLIMIT",
        // Dispatched all along, but absent from the registry, so command-line
        // completion never offered them.
        "ISAVEBAK",
        "SAVETIME",
        "FILEASSOC",
        // Reset selected entities' overrides to follow their layer.
        "SETBYLAYER",
        // One-line script form: `-SETBYLAYER [COLOR] [LTYPE] ...`.
        "-SETBYLAYER",
        // Remove duplicate objects; set drawing base point; audit integrity;
        // read/write system variables.
        "OVERKILL",
        "BASE",
        "AUDIT",
        "SETVAR",
        "SCRIPT",
        "SCR",
        "FINDNONPURGEABLE",
        "3DORBIT",
        "3O",
        "ABOUT",
        "CHECKFORUPDATES",
        "POPMENU",
        "ATTACH",
        "ATTDISP",
        "ATTEXT",
        "ATTIN",
        "ATTOUT",
        "BACKGROUND",
        "CDIMSTY",
        "CELTSCALE",
        "CHANGELOG",
        "CHPROP",
        "CLAYER",
        "CLEAR",
        "CLR",
        "COLORSCHEME",
        "COUNT",
        "DATAEXTRACTION",
        "-DATAEXTRACTION",
        "DE",
        "DESELALL",
        "DESELECT",
        "SELECT",
        "SELECTPREVIOUS",
        "PSELECT",
        "DIMSTYLE",
        "DONATE",
        "DRAWORDER",
        "DRAWORDER_FRONT",
        "DRAWORDER_BACK",
        "DRAWORDER_ABOVE",
        "DRAWORDER_UNDER",
        "DWGPROP",
        "DWGPROPS",
        "EATTEXT",
        "EXIT",
        "EXPORT",
        "EXPORTSTEP",
        "EXPORTSTL",
        "PNGOUT",
        "JPGOUT",
        "BMPOUT",
        "TIFOUT",
        "SVGOUT",
        "WMFOUT",
        "EXTERNALREFERENCES",
        "EXTERNALREFERENCESCLOSE",
        "ERSTATE",
        "POINTCLOUDMANAGER",
        "POINTCLOUDMANAGERCLOSE",
        "EXTRIM",
        "FILETAB",
        "FIND",
        "FLATTEN",
        "HELP",
        "HIDEOBJECTS",
        "POINTCLOUDHIDE",
        "IM",
        "IMAGE",
        "IMAGEATTACH",
        "TRANSPARENCY",
        "IMAGEEMBED",
        "IMPORTOBJ",
        "ISOLATEOBJECTS",
        "LA",
        "LAYER",
        "LAYERS",
        "LAYISO",
        "LAYON",
        "LAYOUTMANAGER",
        "LAYOUTPANEL",
        "LAYOUTTAB",
        "LAYTHW",
        "LAYUNISO",
        "LAYWALK",
        "LI",
        "LINETYPE",
        "LIST",
        "LTSCALE",
        "LWDISPLAY",
        "LWEIGHT",
        "MASSPROP",
        "MLEADERSTYLE",
        "MLSTYLE",
        "MS",
        "MSPACE",
        "CHSPACE",
        "ALIGNSPACE",
        "NAVVCUBE",
        "NEW",
        "QNEW",
        "OBJIMPORT",
        "IFC2PLAN",
        "IMPORT",
        "ACISIN",
        "WMFIN",
        "SVGIN",
        "DGNIMPORT",
        "-DGNIMPORT",
        "OPEN",
        "ORTHO",
        "P",
        "PAN",
        "PAGESETUP",
        "PERF",
        "PERSP",
        "PLOT",
        "PREVIEW",
        "PRINTERS",
        "PLOTSTYLE",
        "PLOTSTYLEEDITOR",
        "PLOTSTYLEPANEL",
        "PR",
        "PRINT",
        "PROPERTIES",
        "PROPS",
        "PSPACE",
        "PURGE",
        "QP",
        "QUICKPRINT",
        "QS",
        "QSAVE",
        "QSELECT",
        "QUIT",
        "REDO",
        "RENAME",
        "REPORT",
        "SA",
        "SAVE",
        "SAVEAS",
        "DXFOUT",
        "SCALETEXT",
        // Set or multiply the X, Y and Z scale of block references.
        "BSCALE",
        "SELECTALL",
        "SELECTSIMILAR",
        "SELSIM",
        // Draw a new object of the same type as the selected one. (#239)
        "ADDSELECTED",
        // Explode a block reference and keep its attribute values as text.
        "BURST",
        // Explode and give the pieces the properties named on the command line.
        "XPLODE",
        // Outline of origin planes, open sketch and solid bodies.
        "BROWSER",
        // Open and close a sketch: a drawing plane, a square-on view and
        // snapping, held together until the profile is done.
        "CREATESKETCH",
        "FINISHSKETCH",
        "SHEETSET",
        "SHEETSETHIDE",
        "NEWSHEETSET",
        "OPENSHEETSET",
        "SSMAUTOOPEN",
        "SSLOCATE",
        "SSMPOLLTIME",
        "SSMSHEETSTATUS",
        "SSMSTATE",
        "SSFOUND",
        "SHORTCUTS",
        "SSM",
        "STEPOUT",
        "FBXEXPORT",
        "STLOUT",
        "STPOUT",
        "STYLE",
        "STYLESMANAGER",
        "TABLESTYLE",
        "BAUTHORPALETTE",
        "BAUTHORPALETTECLOSE",
        "BPARAMETERS",
        "BPARAMETERSCLOSE",
        "TOOLPALETTES",
        "TOOLPALETTESCLOSE",
        "TP",
        "TS",
        "U",
        "UCS",
        "UCSICON",
        "UNDERLAY",
        "UNDO",
        "UNISOLATEOBJECTS",
        "USERI",
        "USERR",
        "VIEW",
        "-VIEW",
        "VPORTS",
        "VS",
        "WB",
        "WBLOCK",
        "WEBVERSION",
        "XA",
        "XATTACH",
        "XDATA",
        "XR",
        "XREF",
        "-XREF",
        "-ATTACH",
        "XRELOAD",
        "ZOOM",
        "ZS",
    ]
});

#[cfg(test)]
mod marquee_cancel_tests {
    use crate::app::{GripPendingValue, Message, OpenCADStudio};
    use crate::scene::model::object::GripMenuAction;
    use crate::scene::pick::grip::GripEdit;
    use document::Handle;
    use iced::time::Instant;

    fn fresh() -> OpenCADStudio {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        app
    }

    /// Arm a held box drag.
    fn arm_marquee(app: &mut OpenCADStudio) {
        let i = app.active_tab;
        let mut sel = app.tabs[i].scene.selection.borrow_mut();
        sel.input.left_down = true;
        sel.input.left_press_pos = Some(iced::Point::new(10.0, 10.0));
        sel.input.left_press_time = Some(Instant::now());
        sel.input.left_dragging = true;
        sel.gesture.box_anchor = Some(iced::Point::new(10.0, 10.0));
        sel.gesture.box_anchor_world = Some(glam::DVec3::new(1.0, 2.0, 0.0));
        sel.gesture.box_current = Some(iced::Point::new(40.0, 40.0));
        sel.gesture.box_crossing = true;
        sel.gesture.box_crossing_locked = true;
    }

    /// Arm a held lasso drag.
    fn arm_lasso(app: &mut OpenCADStudio) {
        let i = app.active_tab;
        let mut sel = app.tabs[i].scene.selection.borrow_mut();
        sel.input.left_down = true;
        sel.input.left_press_pos = Some(iced::Point::new(10.0, 10.0));
        sel.input.left_press_time = Some(Instant::now());
        sel.input.left_dragging = true;
        sel.gesture.poly_active = true;
        sel.gesture.poly_points = vec![iced::Point::new(10.0, 10.0), iced::Point::new(20.0, 30.0)];
        sel.gesture.poly_crossing = true;
    }

    #[test]
    fn typing_a_command_cancels_a_half_drawn_marquee() {
        let mut app = fresh();
        arm_marquee(&mut app);
        let i = app.active_tab;

        let _ = app.dispatch_command("LINE");

        let sel = app.tabs[i].scene.selection.borrow();
        assert!(!sel.input.left_down);
        assert!(sel.input.left_press_pos.is_none());
        assert!(sel.input.left_press_time.is_none());
        assert!(!sel.input.left_dragging);
        assert!(sel.gesture.box_anchor.is_none());
        assert!(sel.gesture.box_anchor_world.is_none());
        assert!(sel.gesture.box_current.is_none());
        assert!(!sel.gesture.box_crossing);
        assert!(!sel.gesture.box_crossing_locked);
    }

    #[test]
    fn typing_a_command_cancels_a_held_lasso() {
        let mut app = fresh();
        arm_lasso(&mut app);
        let i = app.active_tab;

        let _ = app.dispatch_command("LINE");

        let sel = app.tabs[i].scene.selection.borrow();
        assert!(!sel.input.left_down);
        assert!(sel.input.left_press_pos.is_none());
        assert!(sel.input.left_press_time.is_none());
        assert!(!sel.input.left_dragging);
        assert!(!sel.gesture.poly_active);
        assert!(sel.gesture.poly_points.is_empty());
        assert!(!sel.gesture.poly_crossing);
    }

    #[test]
    fn an_aliased_command_cancels_it_as_well() {
        let mut app = fresh();
        arm_marquee(&mut app);
        let i = app.active_tab;

        let _ = app.dispatch_command("L");

        assert_eq!(
            app.tabs[i].active_cmd.as_deref().map(|cmd| cmd.name()),
            Some("LINE")
        );
        let sel = app.tabs[i].scene.selection.borrow();
        assert!(sel.gesture.box_anchor.is_none());
        assert!(sel.gesture.box_anchor_world.is_none());
    }

    #[test]
    fn a_transparent_command_leaves_the_marquee_alone() {
        let mut app = fresh();
        arm_marquee(&mut app);
        let i = app.active_tab;

        let _ = app.dispatch_command("ORTHO");

        let sel = app.tabs[i].scene.selection.borrow();
        assert!(sel.input.left_down);
        assert!(sel.input.left_press_pos.is_some());
        assert!(sel.input.left_press_time.is_some());
        assert!(sel.input.left_dragging);
        assert!(sel.gesture.box_anchor.is_some());
        assert!(sel.gesture.box_anchor_world.is_some());
        assert!(sel.gesture.box_current.is_some());
        assert!(sel.gesture.box_crossing);
        assert!(sel.gesture.box_crossing_locked);
    }

    #[test]
    fn starting_a_command_cancels_a_grip_value_edit() {
        let mut app = fresh();
        let i = app.active_tab;
        let handle = Handle::new(42);
        app.tabs[i].active_grip =
            Some(GripEdit::radius(handle, 1, glam::DVec3::new(2.0, 0.0, 0.0)));
        app.grip_edit.grip_pending = Some(GripPendingValue {
            handle,
            grip_id: 1,
            action: GripMenuAction::Radius,
            label: "New radius",
            diameter: false,
        });
        app.command_line.input = "5".to_string();

        let _ = app.dispatch_command("LINE");

        assert!(app.tabs[i].active_grip.is_none());
        assert!(app.grip_edit.grip_pending.is_none());
        assert!(app.command_line.input.is_empty());
        assert_eq!(
            app.tabs[i].active_cmd.as_deref().map(|cmd| cmd.name()),
            Some("LINE")
        );
    }

    #[test]
    fn command_finalize_repeats_last_cmd() {
        let mut app = fresh();
        let i = app.active_tab;
        assert_eq!(app.tabs[i].last_cmd, None);

        // Run LINE command
        let _ = app.dispatch_command("LINE");
        assert_eq!(app.tabs[i].last_cmd.as_deref(), Some("LINE"));

        // Cancel LINE with Escape
        let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::Escape));
        assert!(app.tabs[i].active_cmd.is_none());
        assert_eq!(app.tabs[i].last_cmd.as_deref(), Some("LINE"));

        // Press Enter (CommandFinalize) on empty command line repeats LINE
        let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::Finalize));
        assert_eq!(
            app.tabs[i].active_cmd.as_deref().map(|cmd| cmd.name()),
            Some("LINE")
        );
    }

    #[test]
    fn plugin_panel_toggle_by_command_and_title() {
        use ocs_plugin_api::dialog::PanelDef;
        use ocs_plugin_api::host::HostApi;

        let mut app = fresh();
        let i = app.active_tab;

        // Register a panel
        let panel_def = PanelDef::new("sample_palette", "Sample Palette")
            .with_width(360.0)
            .with_command("SAMPLEPALETTE");

        {
            let mut host = crate::app::plugin_host::HostSession::new(&mut app, i);
            assert!(host.register_panel(panel_def));
        }

        // Initially panel is registered and not visible
        assert!(!app.plugin_panels.get("sample_palette").unwrap().visible);
        assert!(app
            .command_line
            .dynamic_commands
            .contains(&"SAMPLEPALETTE".to_string()));

        // A name a LISP file registers runs from the menus until it goes;
        // an expression always, answered at the command line without LISP.
        use crate::ui::runnable::runs;
        assert!(runs("SAMPLEPALETTE") && runs("_ENDP") && !runs("^C^CMYLISPCMD"));
        crate::app::plugin_host::HostSession::new(&mut app, i).register_command_name("mylispcmd");
        assert!(runs("^C^CMYLISPCMD"));
        app.rebuild_ribbon_modules();
        assert!(runs("^C^CMYLISPCMD"));
        crate::app::plugin_host::HostSession::new(&mut app, i).unregister_command_name("mylispcmd");
        assert!(!runs("^C^CMYLISPCMD"));
        for line in ["(princ)", "(alert \"hi\")", "^C^C(princ);LINE"] {
            assert!(runs(line));
        }
        let before = app.command_line.history.len();
        let _ = app.update(Message::MenuCommand("(princ)".into()));
        assert!(app.command_line.history.len() > before);

        // Dispatch SAMPLEPALETTE command to toggle on
        let _ = app.dispatch_command("SAMPLEPALETTE");
        assert!(app.plugin_panels.get("sample_palette").unwrap().visible);

        // Dispatch SAMPLEPALETTE command to toggle off
        let _ = app.dispatch_command("SAMPLEPALETTE");
        assert!(!app.plugin_panels.get("sample_palette").unwrap().visible);

        // Dispatch with spaces or lowercase "sample palette"
        let _ = app.dispatch_command("sample palette");
        assert!(app.plugin_panels.get("sample_palette").unwrap().visible);

        let _ = app.dispatch_command("samplepalette");
        assert!(!app.plugin_panels.get("sample_palette").unwrap().visible);
    }

    #[test]
    fn plugin_show_dialog_opens_modal() {
        use ocs_plugin_api::dialog::{DialogControl, DialogDef, DialogResponse, DialogRow};
        use ocs_plugin_api::host::HostApi;

        let mut app = fresh();
        let i = app.active_tab;

        let dialog =
            DialogDef::new("Test Modal").with_row(DialogRow::single(DialogControl::Text {
                id: "name".to_string(),
                label: "Name".to_string(),
                default: "DefaultVal".to_string(),
            }));

        {
            let mut host = crate::app::plugin_host::HostSession::new(&mut app, i);
            let resp = host.show_dialog(dialog);
            assert!(matches!(resp, DialogResponse::Cancelled));
        }

        assert!(app.plugins.plugin_dialog_state.is_some());
        assert_eq!(app.active_modal, Some(crate::app::ModalKind::PluginDialog));
        assert_eq!(
            app.plugins.plugin_dialog_state.as_ref().unwrap().title(),
            "Test Modal"
        );
    }

    #[test]
    fn plugin_quad_pick_delivers_to_owner_and_unknown_panel_errors() {
        use ocs_plugin_api::dialog::{QuadActionDef, QuadItemDef, QuadPanelDef};
        use ocs_plugin_api::host::CustomGripResponse;
        use ocs_plugin_api::ribbon::owned::OwnedIconKind;

        let mut app = fresh();
        let i = app.active_tab;
        // Test liveness: the in-process sink marks the plugin loaded+alive in
        // the grips' visibility predicate (thread-local, so no cross-test
        // bleed), and the global quad store keys the registration by plugin.
        crate::plugin::grip_points::install_in_process_sink("quadtest.plugin", |_, _| {
            CustomGripResponse::default()
        });
        let plugin_id = "quadtest.plugin";
        let callback_panel = QuadPanelDef::new("align", "Align").with_item(QuadItemDef {
            control_id: "flip".to_string(),
            label: "Flip".to_string(),
            icon: OwnedIconKind::Glyph("F".to_string()),
            action: QuadActionDef::Callback,
        });
        let command_panel = QuadPanelDef::new("cmds", "Commands").with_item(QuadItemDef {
            control_id: "line".to_string(),
            label: "Line".to_string(),
            icon: OwnedIconKind::Glyph("L".to_string()),
            action: QuadActionDef::Command("LINE".to_string()),
        });

        // Register through the host session (the wire path's storage).
        {
            let mut host = crate::app::plugin_host::HostSession::new(&mut app, i);
            assert_eq!(
                host.register_quad_panels(plugin_id, &[callback_panel, command_panel]),
                vec![true, true]
            );
        }

        // The model feed: namespaced id, the title as tab label, and the
        // `quadplugin:` command on the item.
        let feed = crate::app::plugin_host::plugin_quad_panels(&app.plugin_ui.disabled_plugins);
        let registered = feed
            .iter()
            .find(|panel| panel.id == "plugin:quadtest.plugin:align")
            .expect("registered quad panel joins the model feed");
        assert_eq!(registered.label, "Align");
        assert_eq!(
            registered.items[0].command,
            "quadplugin:quadtest.plugin:align:flip"
        );

        // The pick dispatch: a Callback item is delivered to the owner as a
        // quad action notification and never started as a command.
        let _ = app.quad_plugin_action("quadplugin:quadtest.plugin:align:flip");
        let log = crate::plugin::v4_support::take_test_dispatch_log();
        assert_eq!(
            log.iter()
                .filter(|entry| entry.starts_with("QuadAction"))
                .count(),
            1,
            "exactly one owner-targeted quad action: {log:?}"
        );
        assert!(log
            .iter()
            .any(|entry| entry == "QuadAction(align.flip, 0 handles)"));
        assert!(app.tabs[i].active_cmd.is_none());

        // The dead-tile fix: a Command item's verb dispatches host-side,
        // exactly like a plain quad item.
        let _ = app.quad_plugin_action("quadplugin:quadtest.plugin:cmds:line");
        assert_eq!(
            app.tabs[i].active_cmd.as_deref().map(|cmd| cmd.name()),
            Some("LINE")
        );
        let _ = app.update(crate::app::Message::CommandLine(crate::ui::command_line::CommandLineMsg::Escape));
        assert!(app.tabs[i].active_cmd.is_none());

        // The scheme is the pick path's own: the generic dispatcher treats
        // even a REGISTERED triple as an unknown command (no notification),
        // so command line / automation / script can never reach the surface.
        let _ = app.dispatch_command("quadplugin:quadtest.plugin:align:flip");
        let log = crate::plugin::v4_support::take_test_dispatch_log();
        assert!(
            log.iter().all(|entry| !entry.starts_with("QuadAction")),
            "the dispatcher must not deliver quad actions: {log:?}"
        );
        assert!(
            app.command_line
                .last_error
                .as_deref()
                .is_some_and(|error| error.contains("Unknown command")),
            "a dispatcher quadplugin: line must answer the unknown-command error"
        );

        // An unknown panel answers the same way on both doors.
        let _ = app.dispatch_command("quadplugin:quadtest.plugin:nope:flip");
        let log = crate::plugin::v4_support::take_test_dispatch_log();
        assert!(
            log.iter().all(|entry| !entry.starts_with("QuadAction")),
            "an unknown panel must deliver nothing: {log:?}"
        );
        assert!(
            app.command_line
                .last_error
                .as_deref()
                .is_some_and(|error| error.contains("Unknown command")),
            "unknown panel must answer the unknown-command error"
        );

        // The raw dispatch probe: None, no notification, no error.
        assert!(app
            .try_dispatch_command("quadplugin:a:b:c", super::CommandSource::Program)
            .is_none());
        assert!(crate::plugin::v4_support::take_test_dispatch_log().is_empty());

        // A pick whose owner turned invisible (died/disabled since the quad
        // was built) delivers nothing but the honest error.
        crate::plugin::grip_points::remove_in_process_sink(plugin_id);
        let _ = app.quad_plugin_action("quadplugin:quadtest.plugin:align:flip");
        let log = crate::plugin::v4_support::take_test_dispatch_log();
        assert!(
            log.iter().all(|entry| !entry.starts_with("QuadAction")),
            "an invisible owner must deliver nothing: {log:?}"
        );
        assert!(
            app.command_line
                .last_error
                .as_deref()
                .is_some_and(|error| error.contains("Unknown command")),
            "an invisible owner's pick must answer the unknown-command error"
        );

        // Teardown parity: unregister removes only the owner's ids.
        {
            let mut host = crate::app::plugin_host::HostSession::new(&mut app, i);
            assert_eq!(
                host.unregister_quad_panels(plugin_id, &["align", "nope"]),
                vec![true, false]
            );
        }
        let feed = crate::app::plugin_host::plugin_quad_panels(&app.plugin_ui.disabled_plugins);
        assert!(feed
            .iter()
            .all(|panel| panel.id != "plugin:quadtest.plugin:align"));
    }
}

/// `cmd` without its leading `_` / `.` name prefixes (`_LINE`, `.LINE`,
/// `._LINE`), or `None` when it carries none.
fn strip_command_prefixes(cmd: &str) -> Option<&str> {
    let bare = cmd.trim_start_matches(['_', '.']);
    (bare.len() != cmd.len() && !bare.is_empty()).then_some(bare)
}

#[cfg(test)]
mod ribbon_highlight_tests {
    use crate::app::OpenCADStudio;

    fn fresh() -> OpenCADStudio {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        app
    }

    #[test]
    fn a_typed_alias_lights_the_button_of_the_command_it_starts() {
        let mut app = fresh();
        let _ = app.dispatch_command_or_suggest("O");
        assert!(app.tabs[app.active_tab].active_cmd.is_some());
        assert_eq!(app.ribbon.active_tool(), Some("OFFSET"));
        let _ = app.dispatch_command_or_suggest("L");
        assert_eq!(app.ribbon.active_tool(), Some("LINE"));
    }

    #[test]
    fn a_transparent_command_keeps_the_running_command_lit() {
        let mut app = fresh();
        let _ = app.dispatch_command_or_suggest("LINE");
        let _ = app.dispatch_command_or_suggest("'ZOOM E");
        assert!(app.tabs[app.active_tab].active_cmd.is_some());
        assert_eq!(app.ribbon.active_tool(), Some("LINE"));
    }

    #[test]
    fn a_one_shot_command_leaves_nothing_lit() {
        // REGEN cancels the running LINE and finishes at once, so neither
        // its own button nor LINE's may stay lit.
        let mut app = fresh();
        let _ = app.dispatch_command_or_suggest("LINE");
        let _ = app.dispatch_command_or_suggest("REGEN");
        assert!(app.tabs[app.active_tab].active_cmd.is_none());
        assert_eq!(app.ribbon.active_tool(), None);
    }
}

#[cfg(test)]
mod stretch_preselection_tests {
    use super::*;
    use document::entities::Line;
    use document::types::Vector3;
    use glam::DVec3;

    fn fresh() -> OpenCADStudio {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        app
    }

    #[test]
    fn narrow_crossing_at_survey_coordinates_only_stretches_the_picked_end() {
        let mut app = fresh();
        let i = app.active_tab;
        let start = DVec3::new(6_517_635.8866, 6_568_362.4997, 0.0);
        let end = start + DVec3::new(2.51, 0.29, 0.0);
        let line =
            document::EntityType::Line(Line::from_coords(start.x, start.y, 0.0, end.x, end.y, 0.0));
        let handle = app.tabs[i].scene.add_entity(line);
        app.tabs[i].scene.select_entities(&[handle]);
        app.tabs[i].last_crossing_window = Some((
            [start.x - 0.04, start.y - 0.04],
            [start.x + 0.04, start.y + 0.04],
        ));
        let _ = app.dispatch_command("STRETCH");
        let target = start + DVec3::new(0.12, 0.16, 0.0);
        let tab = &mut app.tabs[i];
        let cmd = tab.active_cmd.as_mut().unwrap();
        cmd.on_point(start);
        let preview = cmd
            .preview_extras_mut()
            .unwrap()
            .preview_entities(&tab.scene.session.document, target);
        let check = |entity: &document::EntityType| {
            let document::EntityType::Line(line) = entity else {
                panic!("expected line");
            };
            assert_eq!(line.start, Vector3::new(target.x, target.y, 0.0));
            assert_eq!(line.end, Vector3::new(end.x, end.y, 0.0));
        };
        check(&preview[0]);
        let result = cmd.on_point(target);
        let _ = app.apply_cmd_result(result);
        let document = &app.tabs[i].scene.session.document;
        check(document.get_entity(handle).unwrap());
    }

    #[test]
    fn preselected_crossing_window_stretches_only_contained_endpoints() {
        let mut app = fresh();
        let i = app.active_tab;
        let line = document::EntityType::Line(Line::from_points(
            Vector3::new(0.0, 0.0, 0.0),
            Vector3::new(10.0, 0.0, 0.0),
        ));
        let handle = app.tabs[i].scene.session.document.add_entity(line).unwrap();
        app.tabs[i].scene.select_entities(&[handle]);
        app.tabs[i].last_crossing_window = Some(([5.0, -2.0], [15.0, 2.0]));

        let _ = app.dispatch_command("STRETCH");

        assert!(app.tabs[i].active_cmd.is_some());
        let cmd_prompt = app.tabs[i].active_cmd.as_ref().unwrap().prompt();
        assert_eq!(cmd_prompt, "STRETCH  Specify base point:");

        // Pick base point
        let res = app.tabs[i]
            .active_cmd
            .as_mut()
            .unwrap()
            .on_point(DVec3::new(10.0, 0.0, 0.0));
        let _ = app.apply_cmd_result(res);

        // Pick destination point
        let res = app.tabs[i]
            .active_cmd
            .as_mut()
            .unwrap()
            .on_point(DVec3::new(15.0, 0.0, 0.0));
        let _ = app.apply_cmd_result(res);

        // Check line: start (0,0,0) didn't move; end (10,0,0) moved to (15,0,0)
        let ent = app.tabs[i].scene.session.document.get_entity(handle).unwrap();
        let document::EntityType::Line(l) = ent else {
            panic!("expected line");
        };
        assert_eq!(l.start, Vector3::new(0.0, 0.0, 0.0));
        assert_eq!(l.end, Vector3::new(15.0, 0.0, 0.0));
    }

    #[test]
    fn a_crossing_window_stretches_a_wipeout_frame() {
        let mut app = fresh();
        let i = app.active_tab;
        let wipeout = document::EntityType::Wipeout(Box::new(document::entities::Wipeout::rectangular(
            Vector3::new(0.0, 0.0, 0.0),
            4.0,
            2.0,
        )));
        let handle = app.tabs[i].scene.session.document.add_entity(wipeout).unwrap();
        app.tabs[i].scene.select_entities(&[handle]);
        app.tabs[i].last_crossing_window = Some(([3.0, -1.0], [5.0, 3.0]));

        let _ = app.dispatch_command("STRETCH");
        for point in [DVec3::new(4.0, 0.0, 0.0), DVec3::new(6.0, 0.0, 0.0)] {
            let res = app.tabs[i].active_cmd.as_mut().unwrap().on_point(point);
            let _ = app.apply_cmd_result(res);
        }

        let ent = app.tabs[i].scene.session.document.get_entity(handle).unwrap();
        let document::EntityType::Wipeout(w) = ent else {
            panic!("expected wipeout");
        };
        let xs: Vec<f64> = w
            .world_boundary_vertices()
            .iter()
            .map(|p| (p.x * 1e6).round() / 1e6)
            .collect();
        assert!(xs.contains(&0.0), "left side stays: {xs:?}");
        assert!(xs.contains(&6.0), "right side moves to x = 6: {xs:?}");
        assert!(!xs.contains(&4.0), "no corner left at x = 4: {xs:?}");
    }

    /// STRETCH's crossing window keeps its first corner on the drawing when
    /// the view pans before the second corner: the marquee was left at the
    /// pixel the corner had, so it covered other objects than the window
    /// that the second pick selects.
    #[test]
    fn the_crossing_window_marquee_follows_the_drawing_on_pan() {
        let mut app = fresh();
        let i = app.active_tab;
        app.tabs[i].scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
        let _ = app.dispatch_command("STRETCH");
        let first = DVec3::new(3.0, 4.0, 0.0);
        let res = app.tabs[i].active_cmd.as_mut().unwrap().on_point(first);
        let _ = app.apply_cmd_result(res);
        assert_eq!(
            app.tabs[i]
                .active_cmd
                .as_ref()
                .and_then(|cmd| cmd.drag_selection().and_then(|c| c.window_first_corner())),
            Some(first),
            "STRETCH waits for the second corner"
        );
        let bounds = iced::Rectangle {
            x: 0.0,
            y: 0.0,
            width: 800.0,
            height: 600.0,
        };
        let on_screen = |app: &OpenCADStudio| {
            let p = app.tabs[i]
                .scene
                .view_state.camera
                .borrow()
                .project(first, bounds)
                .unwrap();
            iced::Point::new(p.x, p.y)
        };
        let before = on_screen(&app);
        // the marquee as the last cursor move drew it
        app.tabs[i].scene.selection.borrow_mut().gesture.preview_box =
            Some((before, iced::Point::new(700.0, 500.0), true));

        app.pan_active_view(i, 120.0, -80.0, std::time::Instant::now());

        let after = on_screen(&app);
        assert!(
            (after.x - before.x).abs() > 50.0,
            "the pan moved the drawing: {before:?} {after:?}"
        );
        let (anchor, _, _) = app.tabs[i]
            .scene
            .selection
            .borrow()
            .gesture
            .preview_box
            .unwrap();
        assert!(
            (anchor.x - after.x).abs() < 0.5 && (anchor.y - after.y).abs() < 0.5,
            "marquee corner {anchor:?}, first corner now at {after:?}"
        );
    }

    /// The window's far corner is the cursor: a pan or zoom before the next
    /// cursor move leaves it at the cursor's place, not where the last
    /// move drew it.
    #[test]
    fn the_crossing_window_far_corner_stays_at_the_cursor_on_pan() {
        let mut app = fresh();
        let i = app.active_tab;
        app.tabs[i].scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
        let _ = app.dispatch_command("STRETCH");
        let first = DVec3::new(3.0, 4.0, 0.0);
        let res = app.tabs[i].active_cmd.as_mut().unwrap().on_point(first);
        let _ = app.apply_cmd_result(res);
        let cursor = iced::Point::new(300.0, 200.0);
        app.tabs[i].scene.selection.borrow_mut().input.last_move_pos = Some(cursor);
        app.tabs[i].scene.selection.borrow_mut().gesture.preview_box = Some((
            iced::Point::new(10.0, 10.0),
            iced::Point::new(700.0, 500.0),
            true,
        ));

        app.pan_active_view(i, 120.0, -80.0, std::time::Instant::now());

        let (_, far, _) = app.tabs[i]
            .scene
            .selection
            .borrow()
            .gesture
            .preview_box
            .unwrap();
        assert!(
            (far.x - cursor.x).abs() < 0.5 && (far.y - cursor.y).abs() < 0.5,
            "far corner {far:?}, cursor {cursor:?}"
        );
    }

    #[test]
    fn preselected_without_crossing_window_moves_rigidly() {
        let mut app = fresh();
        let i = app.active_tab;
        let line = document::EntityType::Line(Line::from_points(
            Vector3::new(0.0, 0.0, 0.0),
            Vector3::new(10.0, 0.0, 0.0),
        ));
        let handle = app.tabs[i].scene.session.document.add_entity(line).unwrap();
        app.tabs[i].scene.select_entities(&[handle]);
        app.tabs[i].last_crossing_window = None;

        let _ = app.dispatch_command("S");

        assert!(app.tabs[i].active_cmd.is_some());
        let cmd_prompt = app.tabs[i].active_cmd.as_ref().unwrap().prompt();
        assert_eq!(cmd_prompt, "STRETCH  Specify base point:");

        // Pick base point
        let res = app.tabs[i]
            .active_cmd
            .as_mut()
            .unwrap()
            .on_point(DVec3::new(0.0, 0.0, 0.0));
        let _ = app.apply_cmd_result(res);

        // Pick destination point
        let res = app.tabs[i]
            .active_cmd
            .as_mut()
            .unwrap()
            .on_point(DVec3::new(5.0, 3.0, 0.0));
        let _ = app.apply_cmd_result(res);

        // Check line: start moved to (5,3,0); end moved to (15,3,0)
        let ent = app.tabs[i].scene.session.document.get_entity(handle).unwrap();
        let document::EntityType::Line(l) = ent else {
            panic!("expected line");
        };
        assert_eq!(l.start, Vector3::new(5.0, 3.0, 0.0));
        assert_eq!(l.end, Vector3::new(15.0, 3.0, 0.0));
    }

    #[test]
    fn stretch_without_preselection_starts_in_crossing_window_step() {
        let mut app = fresh();
        let i = app.active_tab;
        app.tabs[i].scene.session.deselect_all();
        let _ = app.dispatch_command("STRETCH");
        assert!(app.tabs[i].active_cmd.is_some());
        let cmd_prompt = app.tabs[i].active_cmd.as_ref().unwrap().prompt();
        assert_eq!(
            cmd_prompt,
            "STRETCH  Specify first corner of crossing window:"
        );
    }
}
