use super::OpenCADStudio;
use crate::ui::window::drafting_settings::{DraftingSettingsState, DraftingSettingsTab};

/// The Drafting Settings dialog's state, read from the application.
pub(crate) fn drafting_settings_from_app(app: &OpenCADStudio) -> DraftingSettingsState {
    let mut state = DraftingSettingsState {
        active_tab: DraftingSettingsTab::SnapAndGrid,
        snap_on: app.snapper.grid_snap(),
        grid_on: app.panels_shown.show_grid,
        snap_x_input: String::new(),
        snap_y_input: String::new(),
        snap_equal: true,
        grid_x_input: String::new(),
        grid_y_input: String::new(),
        grid_major_input: String::new(),
        grid_adaptive: app.prefs.grid_adaptive,
        grid_beyond_limits: app.prefs.grid_beyond_limits,
        grid_axes: app.prefs.grid_axes,
        isometric: app.prefs.isometric_drafting,
        iso_plane: app.prefs.iso_plane,
        snap_angle_deg: app.prefs.snap_angle_deg,
        polar_on: app.prefs.polar,
        ortho_on: app.drafting_settings.ortho_mode,
        polar_increment_deg: app.prefs.polar_increment_deg,
        polar_relative: app.prefs.polar_relative,
        osnap_on: app.snapper.snap_enabled,
        osnap_aperture_input: format!("{}", app.snapper.osnap_radius_px),
        cloud_classes_input: {
            let classes: Vec<_> = app.snapper.cloud_classes.iter().map(u8::to_string).collect();
            classes.join(", ")
        },
        otrack_on: app.snapper.otrack_enabled,
        snap_modes: app.snapper.enabled.clone(),
        osnap3d_on: app.snapper.snap3d_enabled,
        snap3d_modes: app.snapper.enabled3d.clone(),
        dyn_input_on: app.prefs.dyn_input,
        dyn_prefs: crate::ui::window::drafting_settings::DynInputPrefs {
            pointer: app.dyn_pointer_input(),
            dimension: app.dyn_dimension_input(),
            cartesian: app.prefs.dyn_pointer_cartesian,
            absolute: app.prefs.dyn_pointer_absolute,
            on_type: app.prefs.dyn_pointer_on_type,
            prompt: app.prefs.dyn_prompt,
            grip_dimensions: app.prefs.dyn_grip_dimensions,
            grip_visible: app.prefs.dyn_grip_visible,
        },
        quick_props_on: app.prefs.quick_properties,
        quick_props_float: app.prefs.quick_properties_float,
        quick_props: crate::ui::window::drafting_settings::QuickPropsPrefs {
            listed: app.prefs.quick_properties_listed,
            quadrant: app.prefs.quick_properties_quadrant,
            distance: app.prefs.quick_properties_distance,
            collapse: app.prefs.quick_properties_collapse,
            rows: app.prefs.quick_properties_rows,
        },
        selection_cycling_on: app.selection_ui.selection_cycling > 0,
        selection_cycling_list: app.selection_ui.selection_cycling.abs() != 1,
    };
    state.show_spacing(&app.drafting_settings.spacing);
    state
}

impl OpenCADStudio {
    /// Turn Dynamic Input on or off with DYNMODE in step: off keeps the mode
    /// negative (temporarily off), on restores it, or 3 when there was none.
    pub(in crate::app) fn set_dyn_input(&mut self, on: bool) {
        self.prefs.dyn_input = on;
        let mode = self.prefs.dyn_mode.abs();
        self.prefs.dyn_mode = match (on, mode) {
            (true, 0) => 3,
            (true, mode) => mode,
            (false, mode) => -mode,
        };
    }

    /// DYNMODE bit 1: pointer input, regardless of F12.
    pub(in crate::app) fn dyn_pointer_input(&self) -> bool {
        self.prefs.dyn_mode.abs() & 1 != 0
    }

    /// DYNMODE bit 2: dimension input, regardless of F12.
    pub(in crate::app) fn dyn_dimension_input(&self) -> bool {
        self.prefs.dyn_mode.abs() & 2 != 0
    }

    /// Show a toggle made outside the open Drafting Settings dialog (the
    /// status bar, a function key) in it: in the checkbox and in the state that the
    /// dialog opened with, so OK does not set the old state back and the
    /// toggle alone does not ask to discard changes.
    pub(in crate::app) fn show_toggle_in_drafting_settings(
        &mut self,
        set: impl Fn(&mut DraftingSettingsState),
    ) {
        for state in [
            &mut self.drafting_settings.drafting_settings_state,
            &mut self.drafting_settings.drafting_settings_saved,
        ]
        .into_iter()
        .flatten()
        {
            set(state);
        }
    }

    pub(super) fn drafting_settings_dirty(&self) -> bool {
        match (&self.drafting_settings.drafting_settings_state, &self.drafting_settings.drafting_settings_saved) {
            (Some(curr), Some(saved)) => curr.is_dirty(saved),
            (Some(_), None) => true,
            _ => false,
        }
    }

    pub(super) fn apply_drafting_settings(&mut self) -> bool {
        let Some(state) = &self.drafting_settings.drafting_settings_state.clone() else {
            return true;
        };
        use crate::ui::window::drafting_settings::applied_spacing;
        let current = self.drafting_settings.spacing;
        let x = applied_spacing(&state.snap_x_input, current.snap[0]);
        let y = applied_spacing(&state.snap_y_input, current.snap[1]);
        let (Some(sx), Some(sy)) = (x, y) else {
            self.command_line
                .push_error(crate::t!("Snap X and Y spacings must be positive numbers.").as_ref());
            return false;
        };
        // When locked, Y follows X so the two can never diverge.
        let sy = if state.snap_equal { sx } else { sy };
        if let Some(live) = &mut self.drafting_settings.drafting_settings_state {
            if live.snap_equal {
                live.snap_y_input = live.snap_x_input.clone();
            }
        }
        let gx = applied_spacing(&state.grid_x_input, current.grid[0]);
        let gy = applied_spacing(&state.grid_y_input, current.grid[1]);
        let gm = crate::ui::window::drafting_settings::parse_grid_major(&state.grid_major_input);
        let (Some(gx), Some(gy), Some(gm)) = (gx, gy, gm) else {
            self.command_line.push_error(
                crate::t!("Grid X/Y spacings must be positive numbers and Major every 2-100.")
                    .as_ref(),
            );
            return false;
        };
        self.panels_shown.show_grid = state.grid_on;
        self.set_view_spacing(
            self.active_tab,
            crate::scene::ViewSpacing {
                snap: [sx, sy],
                grid: [gx, gy],
                major_every: gm,
            },
        );
        self.prefs.grid_adaptive = state.grid_adaptive;
        self.prefs.grid_beyond_limits = state.grid_beyond_limits;
        self.prefs.grid_axes = state.grid_axes;
        self.snapper.grid_snap_on = state.snap_on;
        self.prefs.isometric_drafting = state.isometric;
        self.prefs.iso_plane = state.iso_plane;
        self.sync_iso_axes();
        self.prefs.snap_angle_deg = state.snap_angle_deg;
        self.prefs.polar = state.polar_on;
        self.drafting_settings.ortho_mode = state.ortho_on;
        self.prefs.polar_increment_deg = state.polar_increment_deg;
        self.prefs.polar_relative = state.polar_relative;
        let aperture =
            crate::ui::window::drafting_settings::parse_osnap_aperture(&state.osnap_aperture_input)
                .filter(|v| {
                    (crate::snap::MIN_OSNAP_RADIUS_PX..=crate::snap::MAX_OSNAP_RADIUS_PX)
                        .contains(v)
                });
        let Some(aperture) = aperture else {
            self.command_line
                .push_error("OSNAP capture radius must be between 4 and 40 pixels.");
            return false;
        };
        let classes = &state.cloud_classes_input;
        let Some(classes) = crate::ui::window::drafting_settings::parse_classes(classes) else {
            self.command_line
                .push_error(crate::t!("Class numbers from 0 to 255, such as 2, 6").as_ref());
            return false;
        };
        self.snapper.cloud_classes = classes;
        self.snapper.osnap_radius_px = aperture;
        self.snapper.snap_enabled = state.osnap_on;
        self.snapper.otrack_enabled = state.otrack_on;
        self.snapper.enabled = state.snap_modes.clone();
        self.snapper.snap3d_enabled = state.osnap3d_on;
        self.snapper.enabled3d = state.snap3d_modes.clone();
        let prefs = state.dyn_prefs;
        let mode = i16::from(prefs.pointer) | i16::from(prefs.dimension) << 1;
        self.prefs.dyn_mode = mode;
        self.prefs.dyn_pointer_cartesian = prefs.cartesian;
        self.prefs.dyn_pointer_absolute = prefs.absolute;
        self.prefs.dyn_pointer_on_type = prefs.on_type;
        self.prefs.dyn_prompt = prefs.prompt;
        self.prefs.dyn_grip_dimensions = prefs.grip_dimensions;
        self.prefs.dyn_grip_visible = prefs.grip_visible;
        // Both inputs off is DYNMODE 0: Dynamic Input is off.
        self.set_dyn_input(state.dyn_input_on && mode != 0);
        // A quick-properties list belongs to that panel; switching the panel
        // off here takes the list with it, so switching it back on cannot
        // revive it. Lists are per-tab and a tab switch closes them, so only
        // the active tab can hold one. A docked-panel list stays open.
        if self.prefs.quick_properties && !state.quick_props_on {
            let panel = &mut self.tabs[self.active_tab].properties;
            if panel.open_block_picker.is_some_and(|(_, quick)| quick) {
                panel.open_block_picker = None;
            }
            if panel.open_choice.is_some_and(|(_, quick)| quick) {
                panel.open_choice = None;
            }
        }
        self.prefs.quick_properties = state.quick_props_on;
        self.prefs.quick_properties_float = state.quick_props_float;
        let quick = state.quick_props;
        self.prefs.quick_properties_listed = quick.listed;
        self.prefs.quick_properties_quadrant = quick.quadrant;
        self.prefs.quick_properties_distance = quick.distance;
        self.prefs.quick_properties_collapse = quick.collapse;
        self.prefs.quick_properties_rows = quick.rows;
        self.toggle_selection_cycling(state.selection_cycling_on);
        // SELECTIONCYCLING 2 shows the list box, 1 only the badge (with Tab
        // and Shift+Space); a negative mode keeps its kind while off.
        let mode = self.selection_ui.selection_cycling;
        if mode != 0 {
            let kind = if state.selection_cycling_list { 2 } else { 1 };
            self.set_selection_cycling(kind * mode.signum());
        }
        self.sync_vport_display(self.active_tab);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drafting_settings_tab_switching_not_dirty() {
        let state1 = DraftingSettingsState {
            active_tab: DraftingSettingsTab::SnapAndGrid,
            snap_on: false,
            grid_on: true,
            snap_x_input: "10".to_string(),
            snap_y_input: "10".to_string(),
            snap_equal: true,
            grid_x_input: "10".to_string(),
            grid_y_input: "10".to_string(),
            grid_major_input: "5".to_string(),
            grid_adaptive: true,
            grid_beyond_limits: true,
            grid_axes: true,
            isometric: false,
            iso_plane: crate::app::settings::IsoPlane::Left,
            snap_angle_deg: 0.0,
            polar_on: false,
            ortho_on: false,
            polar_increment_deg: 15.0,
            polar_relative: false,
            osnap_on: true,
            osnap_aperture_input: "15".to_string(),
            cloud_classes_input: String::new(),
            otrack_on: false,
            snap_modes: rustc_hash::FxHashSet::default(),
            osnap3d_on: false,
            snap3d_modes: rustc_hash::FxHashSet::default(),
            dyn_input_on: false,
            dyn_prefs: crate::ui::window::drafting_settings::DynInputPrefs {
                pointer: true,
                dimension: true,
                cartesian: false,
                absolute: false,
                on_type: false,
                prompt: true,
                grip_dimensions: 31,
                grip_visible: 1,
            },
            quick_props_on: false,
            quick_props_float: false,
            quick_props: crate::ui::window::drafting_settings::QuickPropsPrefs {
                listed: false,
                quadrant: 0,
                distance: 12,
                collapse: false,
                rows: 3,
            },
            selection_cycling_on: false,
            selection_cycling_list: true,
        };
        let mut state2 = state1.clone();
        assert!(!state2.is_dirty(&state1));

        // Switching tabs should NOT mark it dirty
        state2.active_tab = DraftingSettingsTab::ObjectSnap;
        assert!(!state2.is_dirty(&state1));

        // Toggling a setting should mark it dirty
        state2.grid_on = false;
        assert!(state2.is_dirty(&state1));
    }

    #[test]
    fn drafting_settings_dirty_toggles() {
        let base = DraftingSettingsState {
            active_tab: DraftingSettingsTab::SnapAndGrid,
            snap_on: false,
            grid_on: true,
            snap_x_input: "10".to_string(),
            snap_y_input: "10".to_string(),
            snap_equal: true,
            grid_x_input: "10".to_string(),
            grid_y_input: "10".to_string(),
            grid_major_input: "5".to_string(),
            grid_adaptive: true,
            grid_beyond_limits: true,
            grid_axes: true,
            isometric: false,
            iso_plane: crate::app::settings::IsoPlane::Left,
            snap_angle_deg: 0.0,
            polar_on: false,
            ortho_on: false,
            polar_increment_deg: 15.0,
            polar_relative: false,
            osnap_on: true,
            osnap_aperture_input: "15".to_string(),
            cloud_classes_input: String::new(),
            otrack_on: false,
            snap_modes: rustc_hash::FxHashSet::default(),
            osnap3d_on: false,
            snap3d_modes: rustc_hash::FxHashSet::default(),
            dyn_input_on: false,
            dyn_prefs: crate::ui::window::drafting_settings::DynInputPrefs {
                pointer: true,
                dimension: true,
                cartesian: false,
                absolute: false,
                on_type: false,
                prompt: true,
                grip_dimensions: 31,
                grip_visible: 1,
            },
            quick_props_on: false,
            quick_props_float: false,
            quick_props: crate::ui::window::drafting_settings::QuickPropsPrefs {
                listed: false,
                quadrant: 0,
                distance: 12,
                collapse: false,
                rows: 3,
            },
            selection_cycling_on: false,
            selection_cycling_list: true,
        };

        let mut modded = base.clone();
        modded.snap_on = true;
        assert!(modded.is_dirty(&base));

        let mut modded = base.clone();
        modded.isometric = true;
        assert!(modded.is_dirty(&base));

        let mut modded = base.clone();
        modded.iso_plane = crate::app::settings::IsoPlane::Top;
        assert!(modded.is_dirty(&base));

        let mut modded = base.clone();
        modded.snap_angle_deg = 45.0;
        assert!(modded.is_dirty(&base));

        let mut modded = base.clone();
        modded.polar_on = true;
        assert!(modded.is_dirty(&base));

        let mut modded = base.clone();
        modded.ortho_on = true;
        assert!(modded.is_dirty(&base));

        let mut modded = base.clone();
        modded.polar_increment_deg = 30.0;
        assert!(modded.is_dirty(&base));

        let mut modded = base.clone();
        modded.osnap_on = false;
        assert!(modded.is_dirty(&base));

        let mut modded = base.clone();
        modded.otrack_on = true;
        assert!(modded.is_dirty(&base));

        let mut modded = base.clone();
        modded.snap_modes.insert(crate::snap::SnapType::Endpoint);
        assert!(modded.is_dirty(&base));

        let mut modded = base.clone();
        modded.osnap3d_on = true;
        assert!(modded.is_dirty(&base));

        let mut modded = base.clone();
        modded.snap3d_modes.insert(crate::snap::SnapType::Vertex);
        assert!(modded.is_dirty(&base));

        let mut modded = base.clone();
        modded.dyn_input_on = true;
        assert!(modded.is_dirty(&base));

        let mut modded = base.clone();
        modded.quick_props_on = true;
        assert!(modded.is_dirty(&base));

        let mut modded = base.clone();
        modded.selection_cycling_on = true;
        assert!(modded.is_dirty(&base));

        let mut modded = base.clone();
        modded.snap_x_input = "5".to_string();
        assert!(modded.is_dirty(&base));

        let mut modded = base.clone();
        modded.snap_y_input = "5".to_string();
        assert!(modded.is_dirty(&base));

        let mut modded = base.clone();
        modded.snap_equal = false;
        assert!(modded.is_dirty(&base));

        let mut modded = base.clone();
        modded.grid_x_input = "5".to_string();
        assert!(modded.is_dirty(&base));

        let mut modded = base.clone();
        modded.grid_y_input = "5".to_string();
        assert!(modded.is_dirty(&base));

        let mut modded = base.clone();
        modded.grid_major_input = "10".to_string();
        assert!(modded.is_dirty(&base));

        let mut modded = base.clone();
        modded.grid_adaptive = false;
        assert!(modded.is_dirty(&base));

        let mut modded = base.clone();
        modded.grid_beyond_limits = false;
        assert!(modded.is_dirty(&base));
    }

    /// POLARMODE 1: the steps count from the segment just drawn (#6150).
    #[test]
    fn polar_angles_can_count_from_the_last_segment() {
        use crate::app::helpers::{polar_constrain, polar_guide};
        use glam::DVec3;
        let mut app = crate::app::OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let turn = 30f64.to_radians();
        let corner = DVec3::new(10.0 * turn.cos(), 10.0 * turn.sin(), 0.0);
        for name in ["LINE", "PLINE", "3DPOLY"] {
            let _ = app.dispatch_command("SETVAR POLARMODE 1");
            let _ = app.dispatch_command(name);
            let command = app.tabs[i].active_cmd.as_mut().unwrap();
            command.on_point(DVec3::ZERO);
            assert_eq!(app.polar_start(i), None, "{name}: no segment yet");
            app.tabs[i].active_cmd.as_mut().unwrap().on_point(corner);
            let start = app.polar_start(i).unwrap();
            assert!((start - turn).abs() < 1e-6, "{name}: {start}");

            // A cursor near the square turn lands on it, and the guide shows.
            let xf = app.tabs[i].ucs_xform();
            let square = corner + DVec3::new(-turn.sin(), turn.cos(), 0.0) * 5.0;
            let near = square + DVec3::new(0.05, 0.05, 0.0);
            let on = polar_constrain(near, corner, 90.0, start, &xf) - corner;
            assert!(on.truncate().dot(corner.truncate()).abs() < 1e-5, "{name}: {on:?}");
            assert!(polar_guide(corner, corner + on, 90.0, start, &xf).is_some());

            let _ = app.dispatch_command("SETVAR POLARMODE 0");
            let _ = app.tabs[i].active_cmd.take();
            assert_eq!(app.polar_start(i), None);
        }
    }

    #[test]
    fn parse_snap_spacing() {
        use crate::ui::window::drafting_settings::{
            format_snap_spacing, parse_grid_major, parse_snap_spacing,
        };
        assert_eq!(parse_snap_spacing("10"), Some(10.0));
        assert_eq!(parse_snap_spacing(" 2.5 "), Some(2.5));
        assert_eq!(parse_snap_spacing("0"), None);
        assert_eq!(parse_snap_spacing("-1"), None);
        assert_eq!(parse_snap_spacing("abc"), None);
        assert_eq!(parse_snap_spacing(""), None);
        // A test thread has the default unit settings: LUNITS 2, LUPREC 4.
        assert_eq!(format_snap_spacing(10.0), "10.0000");
        assert_eq!(parse_grid_major("5"), Some(5));
        assert_eq!(parse_grid_major("1"), None);
        assert_eq!(parse_grid_major("101"), None);
        assert_eq!(parse_grid_major("abc"), None);
    }
}
