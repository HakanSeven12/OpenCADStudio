//! The app side of the QuickCalc pallet: system variables, the clipboard,
//! the command line, picks and the profile settings. The pallet's own state
//! and logic are `ui::window::quick_calc`.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use glam::DVec3;
use iced::{Element, Task};

use super::commands::default_vars;
use super::{DocumentTab, Message, OpenCADStudio};
use crate::calc::{CalcContext, SysVar, SysVars};
use crate::command::CadCommand;
use crate::modules::draw::inquiry::calc_pick::{CalcPickCommand, PickKind};
use crate::ui::dock::PanelId;
use crate::ui::window::quick_calc::{FormMsg, QuickCalcMsg, VarMsg, INPUT_ID};
use crate::ui::command_line::CommandLineMsg;

/// The drawing header's numeric system variables, by the names QuickCalc and
/// the typed-entry reader's `getvar(...)` know them, in the order
/// [`header_numbers`] gives their values.
const HEADER_NUMBERS: [&str; 34] = [
    "lunits",
    "luprec",
    "aunits",
    "auprec",
    "angbase",
    "angdir",
    "insunits",
    "measurement",
    "ltscale",
    "celtscale",
    "textsize",
    "filletrad",
    "chamfera",
    "chamferb",
    "pdmode",
    "pdsize",
    "plinewid",
    "tracewid",
    "sketchinc",
    "thickness",
    "elevation",
    "dimscale",
    "mirrtext",
    "osmode",
    "userr1",
    "userr2",
    "userr3",
    "userr4",
    "userr5",
    "useri1",
    "useri2",
    "useri3",
    "useri4",
    "useri5",
];

/// The values of [`HEADER_NUMBERS`]: a few dozen numbers, cheap to read on
/// every update. The radius, distances and width that FILLET, CHAMFER and
/// PLINE start with are the ones those commands use, which the header does not
/// follow.
fn header_numbers(h: &document::document::HeaderVariables) -> [f64; 34] {
    use crate::modules::draw::defaults;
    let i = |v: i16| f64::from(v);
    [
        i(h.linear_unit_format),
        i(h.linear_unit_precision),
        i(h.angular_unit_format),
        i(h.angular_unit_precision),
        h.angle_base,
        i(h.angle_direction),
        i(h.insertion_units),
        i(h.measurement),
        h.linetype_scale,
        h.current_entity_linetype_scale,
        h.text_height,
        defaults::get_fillet_radius(),
        defaults::get_chamfer_dist1(),
        defaults::get_chamfer_dist2(),
        i(h.point_display_mode),
        h.point_display_size,
        defaults::get_pline_width(),
        h.trace_width,
        h.sketch_increment,
        h.thickness,
        h.elevation,
        h.dim_scale,
        f64::from(u8::from(h.mirror_text)),
        f64::from(h.object_snap_mode),
        h.user_real1,
        h.user_real2,
        h.user_real3,
        h.user_real4,
        h.user_real5,
        i(h.user_int1),
        i(h.user_int2),
        i(h.user_int3),
        i(h.user_int4),
        i(h.user_int5),
    ]
}

/// The system variables `getvar` reads beside [`HEADER_NUMBERS`] and the
/// command defaults of [`default_vars::NAMES`].
const OTHER_VARIABLES: [&str; 10] = [
    "matchmode",
    "clayer",
    "ctextstyle",
    "celtype",
    "cvport",
    "insbase",
    "limmin",
    "limmax",
    "extmin",
    "extmax",
];

/// One system variable by its lowercase name, as of now. Only the extents
/// measure the model, so a plugin that asks for the units does not wait for
/// that.
pub(super) fn sysvar(tab: &DocumentTab, name: &str) -> Option<SysVar> {
    let h = &tab.scene.session.document.header;
    if let Some(index) = HEADER_NUMBERS.iter().position(|known| *known == name) {
        return Some(SysVar::Number(header_numbers(h)[index]));
    }
    Some(match name {
        "matchmode" => SysVar::Number(f64::from(crate::entities::match_props::match_mode())),
        "clayer" | "ctextstyle" | "celtype" => SysVar::Text,
        "cvport" => SysVar::Number(f64::from(tab.scene.current_viewport_number())),
        "insbase" => {
            let base = h.model_space_insertion_base;
            SysVar::Point(DVec3::new(base.x, base.y, base.z))
        }
        "limmin" => {
            let lo = h.model_space_limits_min;
            SysVar::Point(DVec3::new(lo.x, lo.y, 0.0))
        }
        "limmax" => {
            let hi = h.model_space_limits_max;
            SysVar::Point(DVec3::new(hi.x, hi.y, 0.0))
        }
        // A getvar is an explicit read: measure as of this edit, not the last
        // frame (the windowless host draws none).
        "extmin" => SysVar::Point(tab.scene.model_space_extents_exact()?.0),
        "extmax" => SysVar::Point(tab.scene.model_space_extents_exact()?.1),
        _ => SysVar::Number(default_vars::read(&name.to_ascii_uppercase())?),
    })
}

/// The drawing's system variables `getvar` can read, as of now.
pub(super) fn sysvars(tab: &DocumentTab) -> SysVars {
    let map: HashMap<String, SysVar> = HEADER_NUMBERS
        .into_iter()
        .chain(OTHER_VARIABLES)
        .chain(default_vars::NAMES)
        .map(str::to_ascii_lowercase)
        .filter_map(|name| sysvar(tab, &name).map(|value| (name, value)))
        .collect();
    SysVars(Arc::new(move |name: &str| map.get(name).copied()))
}

/// What the typed-entry reader's `$name`, `ans` and `getvar(...)` read:
/// QuickCalc's variables and last answer, and the drawing's numeric system
/// variables. The reader runs where the app is not at hand, so it reads this
/// copy, which [`OpenCADStudio::refresh_entry_lookups`] keeps current.
struct EntryLookups {
    variables: HashMap<String, f64>,
    ans: Option<f64>,
    numbers: [f64; 34],
}

impl crate::entities::entry::EntryHost for EntryLookups {
    fn variable(&self, name: &str) -> Option<f64> {
        // QuickCalc keeps a name lowercase and without its `$`.
        let name = name.trim_start_matches('$').to_ascii_lowercase();
        self.variables.get(&name).copied()
    }

    fn ans(&self) -> Option<f64> {
        self.ans
    }

    fn sysvar(&self, name: &str) -> Option<f64> {
        let name = name.to_ascii_lowercase();
        HEADER_NUMBERS
            .iter()
            .position(|known| *known == name)
            .map(|index| self.numbers[index])
    }
}

/// Bumped by every QuickCalc message: a variable or `ans` may have changed.
static QUICK_CALC_REVISION: AtomicU64 = AtomicU64::new(0);

thread_local! {
    /// The QuickCalc revision and header numbers the entry lookups were last
    /// built from. Per thread: the app updates on one thread, and the apps
    /// that tests run side by side each keep their own.
    static LOOKUPS_BUILT_FROM: std::cell::Cell<Option<(u64, [f64; 34])>> =
        const { std::cell::Cell::new(None) };
}

/// Millimetres per drawing unit; a unitless drawing counts as millimetres.
pub(super) fn base_unit(tab: &DocumentTab) -> f64 {
    super::properties::insunits_to_mm(tab.scene.session.document.header.insertion_units).unwrap_or(1.0)
}

/// The drawing unit as the preview names it (`in mm`).
fn unit_label(tab: &DocumentTab) -> &'static str {
    match tab.scene.session.document.header.insertion_units {
        1 => "in",
        2 => "ft",
        3 => "mi",
        5 => "cm",
        6 => "m",
        7 => "km",
        10 => "yd",
        14 => "dm",
        13 => "µm",
        _ => "mm",
    }
}

fn focus_input<T: Send + 'static>() -> Task<T> {
    let id = iced::widget::Id::new(INPUT_ID);
    Task::batch([
        iced::widget::operation::focus(id.clone()),
        iced::widget::operation::move_cursor_to_end(id),
    ])
}

fn copy_to_clipboard(text: String) -> Task<Message> {
    #[cfg(target_arch = "wasm32")]
    {
        crate::sys::write_clipboard_text(&text);
        Task::none()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        iced::clipboard::write(text).discard()
    }
}

impl OpenCADStudio {
    pub(in crate::app) fn quick_calc_view<'a>(
        &'a self,
        tab: &'a DocumentTab,
        width: f32,
        chrome: crate::ui::dock::Chrome,
    ) -> Element<'a, Message> {
        let pick_step = tab.active_cmd.as_ref().and_then(|c| c.host_display().and_then(|c| c.quick_calc_step()));
        crate::ui::window::quick_calc::view(
            &self.palettes.quick_calc,
            crate::ui::window::quick_calc::Inputs {
                sysvars: Some(sysvars(tab)),
                base_unit: base_unit(tab),
                unit_label: unit_label(tab),
                pick_step,
                theme: self.theme.active_theme.clone(),
            },
            width,
            chrome,
        )
    }

    /// Rebuilds the typed-entry reader's lookups when QuickCalc or the
    /// drawing's numeric system variables changed since they were built. Runs
    /// on every update, so it compares a few dozen numbers and builds nothing
    /// when they are the same.
    pub(in crate::app) fn refresh_entry_lookups(&self) {
        let Some(tab) = self.tabs.get(self.active_tab) else {
            return;
        };
        let numbers = header_numbers(&tab.scene.session.document.header);
        let key = (QUICK_CALC_REVISION.load(Ordering::Relaxed), numbers);
        if LOOKUPS_BUILT_FROM.get() == Some(key) {
            return;
        }
        // Variables and `ans` only: the system variables come from `numbers`,
        // and QuickCalc's own map measures the drawing's extents, work an
        // update must not do.
        let ctx = self.palettes.quick_calc.context(base_unit(tab), None);
        let number = |value: &crate::calc::Value| match value {
            crate::calc::Value::Number(n) => Some(*n),
            crate::calc::Value::Point(_) => None,
        };
        let variables = ctx
            .vars
            .iter()
            .filter_map(|(name, value)| Some((name.clone(), number(value)?)))
            .collect();
        let ans = ctx.ans.as_ref().and_then(number);
        crate::entities::entry::set_entry_host(Some(Arc::new(EntryLookups {
            variables,
            ans,
            numbers,
        })));
        LOOKUPS_BUILT_FROM.set(Some(key));
    }

    fn quick_calc_context(&self) -> CalcContext {
        let tab = &self.tabs[self.active_tab];
        self.palettes.quick_calc.context(base_unit(tab), Some(sysvars(tab)))
    }

    /// QUICKCALC / QC: show the pallet (docked on the right the first time)
    /// with the input focused, or close it when it is showing.
    pub(in crate::app) fn toggle_quick_calc(&mut self) -> Task<Message> {
        if self.dock_panel_visible(PanelId::QuickCalc) {
            return self.on_dock(crate::ui::dock::DockMsg::Close(PanelId::QuickCalc));
        }
        self.float_on_first_open(PanelId::QuickCalc);
        self.palettes.quick_calc.show = true;
        self.dock_open_at_default(PanelId::QuickCalc);
        self.save_config();
        focus_input()
    }

    fn save_quick_calc_settings(&mut self) {
        self.persist_settings_if_changed();
    }

    /// Escape and Ctrl+Enter reach the app as shortcuts even while the input
    /// has focus. Returns the task when QuickCalc handled the key.
    pub(in crate::app) fn quick_calc_shortcut(&mut self, key: &str) -> Option<Task<Message>> {
        if !self.dock_panel_visible(PanelId::QuickCalc) {
            return None;
        }
        let base = key.rsplit('+').next().unwrap_or(key);
        // An open flyout closes first, wherever the focus is.
        if base == "ESCAPE" && self.palettes.quick_calc.flyout.is_some() {
            self.palettes.quick_calc.flyout = None;
            return Some(Task::none());
        }
        // Escape in the variable form cancels it.
        if base == "ESCAPE" && self.palettes.quick_calc.typing && self.palettes.quick_calc.form.is_some() {
            self.palettes.quick_calc.form = None;
            return Some(Task::none());
        }
        if !self.palettes.quick_calc.typing {
            return None;
        }
        let accel = key.starts_with("CTRL+") || key.starts_with("CMD+");
        if base == "ESCAPE" && self.tabs[self.active_tab].active_cmd.is_none() {
            self.palettes.quick_calc.typing = false;
            self.palettes.quick_calc.input.clear();
            self.palettes.quick_calc.hist_idx = None;
            return Some(Task::none());
        }
        if accel && matches!(base, "ENTER" | "RETURN") {
            return Some(self.on_quick_calc(QuickCalcMsg::PasteToCommandLine));
        }
        None
    }

    pub(in crate::app) fn on_quick_calc(&mut self, msg: QuickCalcMsg) -> Task<Message> {
        QUICK_CALC_REVISION.fetch_add(1, Ordering::Relaxed);
        use crate::ui::window::quick_calc::{QuickCalcEffect as Effect, QuickCalcPalette};
        // Only the messages that evaluate the input build the context: every
        // variable and the drawing's system variables, waste for a keystroke.
        let ctx = QuickCalcPalette::needs_context(&msg).then(|| self.quick_calc_context());
        match self.palettes.quick_calc.update(msg, ctx.as_ref()) {
            Effect::None => Task::none(),
            Effect::FocusInput => focus_input(),
            Effect::CursorToEnd => {
                iced::widget::operation::move_cursor_to_end(iced::widget::Id::new(INPUT_ID))
            }
            Effect::Save => {
                self.save_quick_calc_settings();
                Task::none()
            }
            Effect::SaveAndFocus => {
                self.save_quick_calc_settings();
                focus_input()
            }
            Effect::PasteToCommandLine(text) => {
                self.command_line.input.push_str(&text);
                iced::widget::operation::focus(iced::widget::Id::new(
                    crate::ui::command_line::CMD_INPUT_ID,
                ))
            }
            Effect::Copy(text) => copy_to_clipboard(text),
            Effect::Pick(kind) => self.quick_calc_pick(kind),
            Effect::CancelPick => {
                let i = self.active_tab;
                if self.tabs[i]
                    .active_cmd
                    .as_ref()
                    .is_some_and(|c| c.host_display().and_then(|c| c.quick_calc_step()).is_some())
                {
                    return self.update(Message::CommandLine(CommandLineMsg::Escape));
                }
                self.palettes.quick_calc.pick = None;
                Task::none()
            }
            Effect::Var(msg) => self.on_quick_calc_variable(msg),
        }
    }

    fn on_quick_calc_variable(&mut self, msg: VarMsg) -> Task<Message> {
        let tab = &self.tabs[self.active_tab];
        let base = base_unit(tab);
        // Only New and Save evaluate; the snapshot of the drawing's system
        // variables is built for them alone.
        let sys = matches!(msg, VarMsg::New | VarMsg::Form(FormMsg::Save)).then(|| sysvars(tab));
        let qc = &mut self.palettes.quick_calc;
        let insert = |qc: &mut crate::ui::window::quick_calc::QuickCalcPalette, name: &str| {
            qc.append(&format!("${name}"));
            qc.typing = true;
            focus_input()
        };
        match msg {
            VarMsg::New => {
                let ctx = qc.context(base, sys);
                let value = match qc.preview(&ctx) {
                    crate::ui::window::quick_calc::Preview::Ok(value) => Some(value),
                    _ => None,
                };
                qc.open_new_form(value);
                Task::none()
            }
            VarMsg::Edit => {
                qc.open_edit_form();
                Task::none()
            }
            VarMsg::Delete => {
                if let Some(name) = qc.delete_selected() {
                    qc.set_flash(crate::tf!("Deleted ${}", name).into_owned());
                    self.save_quick_calc_settings();
                }
                Task::none()
            }
            VarMsg::Return => match qc.selected_var.clone() {
                Some(name) => insert(qc, &name),
                None => Task::none(),
            },
            VarMsg::Select(name) => {
                qc.selected_var = Some(name);
                Task::none()
            }
            VarMsg::Insert(name) => {
                qc.selected_var = Some(name.clone());
                insert(qc, &name)
            }
            VarMsg::ToggleCategory(category) => {
                qc.toggle_category(category);
                Task::none()
            }
            VarMsg::Form(FormMsg::Save) => {
                if qc.save_form(base, sys).is_some() {
                    self.save_quick_calc_settings();
                }
                Task::none()
            }
            VarMsg::Form(FormMsg::Cancel) => {
                qc.form = None;
                Task::none()
            }
            VarMsg::Form(msg) => {
                qc.form_msg(msg);
                qc.typing = true;
                Task::none()
            }
        }
    }

    /// Start a pick in the drawing. Only one command runs at a time, so a
    /// pick waits until the current command has finished.
    fn quick_calc_pick(&mut self, kind: PickKind) -> Task<Message> {
        let i = self.active_tab;
        if self.tabs[i].active_cmd.is_some() {
            self.palettes.quick_calc
                .set_flash(crate::t!("Finish the current command first").into_owned());
            return Task::none();
        }
        self.palettes.quick_calc.pick = Some(kind);
        self.palettes.quick_calc.typing = false;
        let cmd = CalcPickCommand::new(kind, self.palettes.quick_calc.mode);
        self.command_line.push_info(&cmd.prompt());
        self.tabs[i].active_cmd = Some(Box::new(cmd));
        Task::none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::plugin_host::HostSession;
    use crate::calc::Value;
    use crate::ui::window::quick_calc::{Flyout, KeypadMode, MemoryOp};

    #[test]
    fn a_plugin_that_asks_for_the_units_does_not_measure_the_model() {
        use ocs_plugin_api::host::HostSettingValue;
        let mut app = OpenCADStudio::new_for_test();
        let line = document::entities::Line::from_points(
            document::types::Vector3::new(1.0, 2.0, 3.0),
            document::types::Vector3::new(10.0, 20.0, 30.0),
        );
        let line = app.tabs[0].scene.add_entity(document::EntityType::Line(line));
        let measured = |app: &OpenCADStudio| app.tabs[0].scene.has_resident_tess_memo(line);

        for name in HEADER_NUMBERS
            .into_iter()
            .chain(default_vars::NAMES)
            .chain(["matchmode", "cvport", "insbase", "limmin", "limmax"])
        {
            let read = HostSession::new(&mut app, 0).system_variable(name);
            assert!(read.is_some(), "{name}");
        }
        assert!(!measured(&app));

        assert_eq!(
            HostSession::new(&mut app, 0).system_variable("EXTMAX"),
            Some(HostSettingValue::Text("10,20,30".into()))
        );
        assert!(measured(&app));
    }

    /// A millimetre drawing with the pallet open.
    fn app() -> OpenCADStudio {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        app.tabs[i].scene.session.document.header.insertion_units = 4;
        app
    }

    fn send(app: &mut OpenCADStudio, msgs: impl IntoIterator<Item = QuickCalcMsg>) {
        for msg in msgs {
            let _ = app.on_quick_calc(msg);
        }
    }

    fn enter(app: &mut OpenCADStudio, input: &str) {
        send(
            app,
            [QuickCalcMsg::Input(input.into()), QuickCalcMsg::Submit],
        );
    }

    #[test]
    fn quickcalc_toggles_and_cal_stays_a_command() {
        let mut app = app();
        let _ = app.dispatch_command("QUICKCALC");
        assert!(app.dock_panel_visible(PanelId::QuickCalc));
        let _ = app.dispatch_command("QC");
        assert!(!app.dock_panel_visible(PanelId::QuickCalc));
        let _ = app.dispatch_command("CAL 2+3");
        let last = &app.command_line.history.last().unwrap().text;
        assert!(last.ends_with("= 5"), "{last}");
    }

    #[test]
    fn floats_tall_enough_for_the_keypad() {
        let app = app();
        let float_height = crate::ui::window::quick_calc::float_height();
        // The workspace is the viewport plus the drawing-tab bar beside
        // the docks.
        let tabs = app.dock_workspace_size().1
            - app.tabs[app.active_tab]
                .scene
                .selection
                .borrow()
                .view
                .vp_size
                .1;
        let workspace = |h: f32| {
            app.tabs[app.active_tab]
                .scene
                .selection
                .borrow_mut()
                .view
                .vp_size
                .1 = h - tabs;
        };
        // A short workspace: other pallets float at 60 % of it.
        workspace(700.0);
        let (_, h) = app.dock_float_size(PanelId::QuickCalc);
        assert!(h >= float_height, "{h} < {float_height}");
        assert!(app.dock_float_size(PanelId::Layers).1 < float_height);
        // Never taller than the workspace.
        workspace(300.0);
        assert_eq!(app.dock_float_size(PanelId::QuickCalc).1, 300.0);
    }

    #[test]
    fn variables_are_global_and_getvar_reads_the_drawing() {
        let mut app = app();
        let i = app.active_tab;
        enter(&mut app, "$wall = 3.6m");
        enter(&mut app, "$wall = $wall / 2");
        // Kept in the user settings, not in the drawing.
        assert!(app.tabs[i].scene.named_parameters().is_empty());
        let saved = &app.current_settings().quick_calc.variables;
        assert_eq!(saved.len(), 1);
        assert_eq!(
            saved[0].value,
            Some(crate::ui::window::quick_calc::StoredValue::Number(1800.0))
        );
        // Delete removes it at once and says so.
        send(
            &mut app,
            [
                QuickCalcMsg::Var(VarMsg::Select("wall".into())),
                QuickCalcMsg::Var(VarMsg::Delete),
            ],
        );
        assert!(app.palettes.quick_calc.variables.is_empty());
        assert!(app.current_settings().quick_calc.variables.is_empty());
        assert!(app.palettes.quick_calc.flash.is_some());
        enter(&mut app, "getvar(insunits) + getvar(luprec)");
        let expected = 4.0 + f64::from(app.tabs[i].scene.session.document.header.linear_unit_precision);
        assert_eq!(app.palettes.quick_calc.ans, Some(Value::Number(expected)));
    }

    #[test]
    fn picks_run_as_a_command() {
        let mut app = app();
        let i = app.active_tab;
        // Not while another command runs.
        let _ = app.dispatch_command("LINE");
        send(&mut app, [QuickCalcMsg::Pick(PickKind::Point)]);
        assert_eq!(app.tabs[i].active_cmd.as_ref().unwrap().name(), "LINE");
        let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
        send(
            &mut app,
            [
                QuickCalcMsg::Input("wall + ".into()),
                QuickCalcMsg::Pick(PickKind::Distance),
            ],
        );
        let cmd = app.tabs[i].active_cmd.as_mut().unwrap();
        assert_eq!(cmd.host_display().and_then(|c| c.quick_calc_step()), Some(1));
        cmd.on_point(DVec3::ZERO);
        let done = cmd.on_point(DVec3::new(0.0, 3600.0, 0.0));
        let _ = app.apply_cmd_result(done);
        assert!(app.tabs[i].active_cmd.is_none());
        // The routed message, as the runtime delivers it.
        send(&mut app, [QuickCalcMsg::Picked(Value::Number(3600.0))]);
        assert_eq!(app.palettes.quick_calc.input, "wall + 3600");
    }

    #[test]
    fn keyboard_paste_and_memory() {
        let mut app = app();
        app.palettes.quick_calc.show = true;
        app.dock_open_at_default(PanelId::QuickCalc);
        // Ctrl+Enter sends the value to the command line as a coordinate.
        send(&mut app, [QuickCalcMsg::Input("[1,2] * 2".into())]);
        assert!(app.quick_calc_shortcut("CTRL+ENTER").is_some());
        assert_eq!(app.command_line.input, "2,4");
        // Escape closes a flyout first, then clears what is being typed.
        send(
            &mut app,
            [
                QuickCalcMsg::SetKeypadMode(KeypadMode::Scientific),
                QuickCalcMsg::Input("2 * 435".into()),
                QuickCalcMsg::Flyout(Flyout::Trigonometry),
            ],
        );
        assert!(app.quick_calc_shortcut("ESCAPE").is_some());
        assert_eq!(app.palettes.quick_calc.flyout, None);
        send(&mut app, [QuickCalcMsg::Memory(MemoryOp::Store)]);
        assert!(app.quick_calc_shortcut("ESCAPE").is_some());
        assert!(app.palettes.quick_calc.input.is_empty());
        // Not while typing elsewhere.
        app.palettes.quick_calc.input = "12".into();
        app.palettes.quick_calc.typing = false;
        assert!(app.quick_calc_shortcut("ESCAPE").is_none());
        // The memory flyout inserts a stored value.
        send(
            &mut app,
            [
                QuickCalcMsg::Input(String::new()),
                QuickCalcMsg::Flyout(Flyout::Memory),
                QuickCalcMsg::MemoryInsert(0),
            ],
        );
        assert_eq!(app.palettes.quick_calc.input, "870");
        assert_eq!(app.palettes.quick_calc.flyout, None);
    }
}
