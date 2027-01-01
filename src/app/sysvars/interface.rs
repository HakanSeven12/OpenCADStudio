//! The variables of input, windows and the pointer.

use super::*;

/// DYNMODE.
pub(super) fn setvar_dynmode(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &str,
    value: &Option<String>,
) -> Outcome {
    match &value {
        Some(v) => match v.parse::<i16>() {
            Ok(mode) if (-3..=3).contains(&mode) => {
                app.prefs.dyn_mode = mode;
                app.prefs.dyn_input = mode > 0;
                Ok((format!("DYNMODE = {mode}"), true))
            }
            _ => Err("SETVAR: integer from -3 to 3 required.".into()),
        },
        None => Ok((format!("DYNMODE = {}", app.prefs.dyn_mode), false)),
    }
}

/// Pointer input for second points: polar or
/// cartesian, relative or absolute; and whether its
/// tooltip waits for typing (0) or the prompt (1).
pub(super) fn setvar_dynpiformat(
    app: &mut OpenCADStudio,
    _i: usize,
    name: &str,
    value: &Option<String>,
) -> Outcome {
    {
        let flag = match name {
            "DYNPIFORMAT" => &mut app.prefs.dyn_pointer_cartesian,
            "DYNPICOORDS" => &mut app.prefs.dyn_pointer_absolute,
            "DYNPROMPT" => &mut app.prefs.dyn_prompt,
            _ => &mut app.prefs.dyn_pointer_on_type,
        };
        // DYNPIVIS is 1 by default, so its flag reads inverted; DYNPROMPT
        // is 1 by default too, but its flag reads as it is.
        let inverted = name == "DYNPIVIS";
        match &value {
            Some(v) => match v.trim() {
                "0" | "1" => {
                    *flag = (v.trim() == "1") != inverted;
                    app.dyn_ui.dyn_coord_absolute = app.prefs.dyn_pointer_absolute;
                    app.dyn_ui.dyn_coord_wcs = false;
                    app.dyn_ui.dyn_at_typed = false;
                    Ok((format!("{name} = {}", v.trim()), true))
                }
                _ => Err("SETVAR: 0 or 1 required.".into()),
            },
            None => {
                Ok((format!("{name} = {}", (*flag != inverted) as i32), false))
            }
        }
    }
}

/// The dimensions of a hot grip: which ones show (DYNDIGRIP) and how many at
/// once (DYNDIVIS).
pub(super) fn setvar_dyndigrip(
    app: &mut OpenCADStudio,
    _i: usize,
    name: &str,
    value: &Option<String>,
) -> Outcome {
    let (setting, max) = match name {
        "DYNDIGRIP" => (&mut app.prefs.dyn_grip_dimensions, 31),
        _ => (&mut app.prefs.dyn_grip_visible, 2),
    };
    match &value {
        Some(v) => match v.trim().parse::<u8>() {
            Ok(v) if v <= max => {
                *setting = v;
                Ok((format!("{name} = {v}"), true))
            }
            _ => Err(format!("SETVAR: integer from 0 to {max} required.")),
        },
        None => Ok((format!("{name} = {setting}"), false)),
    }
}

/// ZOOMWHEEL.
pub(super) fn setvar_zoomwheel(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &str,
    value: &Option<String>,
) -> Outcome {
    match &value {
        Some(v) => match parse_bool(v) {
            Some(reversed) => {
                app.prefs.zoom_wheel_reversed = reversed;
                Ok((format!("ZOOMWHEEL = {}", reversed as i32), true))
            }
            None => Err("SETVAR: 0 or 1 required.".into()),
        },
        None => Ok((
            format!("ZOOMWHEEL = {}", app.prefs.zoom_wheel_reversed as i32),
            false,
        )),
    }
}

/// PLANLOCK.
pub(super) fn setvar_planlock(
    app: &mut OpenCADStudio,
    i: usize,
    _name: &str,
    value: &Option<String>,
) -> Outcome {
    match &value {
        Some(v) => match parse_bool(v) {
            Some(on) => {
                app.set_plan_lock(on);
                Ok((format!("PLANLOCK = {}", on as i32), true))
            }
            None => Err("SETVAR: 0 or 1 required.".into()),
        },
        None => Ok((format!("PLANLOCK = {}", app.plan_lock_on(i) as i32), false)),
    }
}

/// REBUILD2DCV (2–32767), REBUILD2DDEGREE (1–11) and REBUILD2DOPTION (0/1):
/// what CVREBUILD offers for a spline.
pub(super) fn setvar_rebuild_2d(
    app: &mut OpenCADStudio,
    _i: usize,
    name: &str,
    value: &Option<String>,
) -> Outcome {
    let (slot, range) = match name {
        "REBUILD2DCV" => (&mut app.prefs.rebuild_2d_cv, 2..=i16::MAX),
        "REBUILD2DDEGREE" => (&mut app.prefs.rebuild_2d_degree, 1..=11),
        _ => (&mut app.prefs.rebuild_2d_option, 0..=1),
    };
    match value {
        Some(v) => match v.trim().parse::<i16>().ok().filter(|v| range.contains(v)) {
            Some(v) => {
                *slot = v;
                Ok((format!("{name} = {v}"), true))
            }
            None => Err(format!(
                "SETVAR: {name} requires an integer between {} and {}.",
                range.start(),
                range.end()
            )),
        },
        None => Ok((format!("{name} = {}", *slot), false)),
    }
}

/// LINETYPE3DPLINE.
pub(super) fn setvar_linetype_3d_pline(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &str,
    value: &Option<String>,
) -> Outcome {
    let Some(value) = value else {
        return Ok((format!("LINETYPE3DPLINE = {}", app.prefs.linetype_3d_pline), false));
    };
    let mode = match parse_bool(value) {
        Some(on) => u8::from(on),
        None if value.trim() == "2" => 2,
        None => return Err("SETVAR: 0, 1 or 2 required.".into()),
    };
    app.set_linetype_3d_pline(mode);
    Ok((format!("LINETYPE3DPLINE = {mode}"), true))
}

/// OSOPTIONS. Bit 1 decides whether object snaps reach the strokes of hatch
/// patterns, in every drawing.
pub(super) fn setvar_osoptions(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &str,
    value: &Option<String>,
) -> Outcome {
    let current = app.prefs.os_options;
    let Some(value) = value else {
        return Ok((format!("OSOPTIONS = {current}"), false));
    };
    let mode = value.trim().parse::<i16>().ok().filter(|v| (0..=7).contains(v))
        .ok_or_else(|| "SETVAR: OSOPTIONS requires an integer between 0 and 7.".to_owned())?;
    app.prefs.os_options = mode;
    if (current ^ mode) & 1 != 0 {
        app.sync_display_options();
        app.snapper.clear_tracking();
        app.snapper.end_cycle();
        for tab in &mut app.tabs {
            tab.snap_result = None;
            tab.scene.bump_geometry();
        }
    }
    Ok((format!("OSOPTIONS = {mode}"), true))
}

/// The widths a lineweight can have, in hundredths of a millimetre.
const LINEWEIGHTS: [i16; 24] = [
    0, 5, 9, 13, 15, 18, 20, 25, 30, 35, 40, 50, 53, 60, 70, 80, 90, 100, 106, 120, 140, 158, 200,
    211,
];

/// LWDEFAULT, in hundredths of a millimetre. Like CELWEIGHT it takes the
/// standard lineweights only.
pub(super) fn setvar_lwdefault(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &str,
    value: &Option<String>,
) -> Outcome {
    let Some(value) = value else {
        return Ok((format!("LWDEFAULT = {}", app.prefs.default_lineweight), false));
    };
    let weight = value
        .trim()
        .parse::<i16>()
        .ok()
        .filter(|weight| LINEWEIGHTS.contains(weight))
        .ok_or_else(|| {
            String::from(
                "SETVAR: LWDEFAULT must be a standard lineweight in hundredths of a millimetre \
                 (0, 5, 9, 13, ... 200, 211).",
            )
        })?;
    app.set_default_lineweight(weight);
    Ok((format!("LWDEFAULT = {weight}"), true))
}

impl OpenCADStudio {
    /// LWDEFAULT, a profile setting: the width of everything drawn with the
    /// Default lineweight. Every drawing is drawn again.
    pub(crate) fn set_default_lineweight(&mut self, weight: i16) {
        if self.prefs.default_lineweight == weight {
            return;
        }
        self.prefs.default_lineweight = weight;
        self.sync_display_options();
        for tab in &mut self.tabs {
            tab.scene.bump_geometry();
        }
        self.save_config();
    }

    /// LINETYPE3DPLINE, a profile setting: 3D polylines stay continuous
    /// (0), draw their linetype (1), or draw it through the vertices (2). Every drawing is drawn again.
    pub(crate) fn set_linetype_3d_pline(&mut self, mode: u8) {
        if self.prefs.linetype_3d_pline == mode {
            return;
        }
        self.prefs.linetype_3d_pline = mode;
        self.sync_display_options();
        for tab in &mut self.tabs {
            tab.scene.bump_geometry();
        }
        self.save_config();
    }
}

/// LINETYPE3DPLINEON / LINETYPE3DPLINEOFF.
fn start_linetype_3d_pline(
    app: &mut OpenCADStudio,
    command_text: &str,
    _i: usize,
) -> Option<Task<Message>> {
    let off = command_text
        .trim()
        .trim_start_matches(['_', '.'])
        .to_ascii_uppercase()
        .starts_with("LINETYPE3DPLINEOFF");
    // ON keeps a pattern that already runs through the vertices.
    let mode = if off { 0 } else { app.prefs.linetype_3d_pline.max(1) };
    app.set_linetype_3d_pline(mode);
    app.command_line.push_output(&format!("LINETYPE3DPLINE = {mode}"));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["LINETYPE3DPLINEON", "LINETYPE3DPLINEOFF"],
    start_linetype_3d_pline
));

pub(super) fn setvar_geomapmode(app: &mut OpenCADStudio, i: usize, _name: &str, value: &Option<String>) -> Outcome {
    match value {
        Some(_) => Err("SETVAR: GEOMAPMODE is read-only here — use the GEOMAP command.".into()),
        None => Ok((format!("GEOMAPMODE = {}", app.tabs[i].scene.geo_map_mode().number()), false)),
    }
}

pub(super) fn setvar_mbuttonpan(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &str,
    value: &Option<String>,
) -> Outcome {
    match &value {
        Some(v) => match parse_bool(v) {
            Some(pan) => {
                app.prefs.mbutton_pan = pan;
                Ok((format!("MBUTTONPAN = {}", pan as i32), true))
            }
            None => Err("SETVAR: 0 or 1 required.".into()),
        },
        None => Ok((
            format!("MBUTTONPAN = {}", app.prefs.mbutton_pan as i32),
            false,
        )),
    }
}

/// The system variable keeps its own range. The
/// Options window reaches further
/// (`settings::ZOOM_FACTOR_MAX`) and may have
/// stored a value above this, which a bare
/// `SETVAR ZOOMFACTOR` still reports; only setting
/// one is held to the range of the variable.
pub(super) fn setvar_zoomfactor(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &str,
    value: &Option<String>,
) -> Outcome {
    match &value {
        Some(v) => match v.parse::<i32>() {
            Ok(factor)
                if (crate::app::settings::ZOOM_FACTOR_MIN
                    ..=crate::app::settings::ZOOM_FACTOR_MAX)
                    .contains(&factor) =>
            {
                app.prefs.zoom_factor = factor;
                Ok((format!("ZOOMFACTOR = {factor}"), true))
            }
            _ => Err(format!(
                "SETVAR: integer from {} to {} required.",
                crate::app::settings::ZOOM_FACTOR_MIN,
                crate::app::settings::ZOOM_FACTOR_MAX
            )),
        },
        None => Ok((format!("ZOOMFACTOR = {}", app.prefs.zoom_factor), false)),
    }
}

/// Bit code of commercial solutions: 0 = no shortcut menus (right-click
/// is Enter), 16 = time-sensitive; everything else is the
/// regular shortcut menu. Reported as the defaults of commercial solutions
/// (11 = default+edit+command menus, +16 when
/// time-sensitive).
pub(super) fn setvar_shortcutmenu(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &str,
    value: &Option<String>,
) -> Outcome {
    {
        use crate::app::settings::RightClickMode;
        let code = |mode: RightClickMode| match mode {
            RightClickMode::EnterFirst => 0,
            RightClickMode::ShortcutMenu => 11,
            RightClickMode::TimeSensitive => 27,
        };
        match &value {
            Some(v) => match v.parse::<i32>() {
                Ok(bits) if (0..=31).contains(&bits) => {
                    app.prefs.right_click_mode = if bits == 0 {
                        RightClickMode::EnterFirst
                    } else if bits & 16 != 0 {
                        RightClickMode::TimeSensitive
                    } else {
                        RightClickMode::ShortcutMenu
                    };
                    Ok((
                        format!(
                            "SHORTCUTMENU = {}",
                            code(app.prefs.right_click_mode)
                        ),
                        true,
                    ))
                }
                _ => Err("SETVAR: integer from 0 to 31 required.".into()),
            },
            None => Ok((
                format!("SHORTCUTMENU = {}", code(app.prefs.right_click_mode)),
                false,
            )),
        }
    }
}

/// SHORTCUTMENUDURATION.
pub(super) fn setvar_shortcutmenuduration(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &str,
    value: &Option<String>,
) -> Outcome {
    match &value {
        Some(v) => match v.parse::<i32>() {
            Ok(ms) if (100..=1000).contains(&ms) => {
                app.prefs.right_click_hold_ms = ms;
                Ok((format!("SHORTCUTMENUDURATION = {ms}"), true))
            }
            _ => Err("SETVAR: integer from 100 to 1000 required.".into()),
        },
        None => Ok((
            format!("SHORTCUTMENUDURATION = {}", app.prefs.right_click_hold_ms),
            false,
        )),
    }
}

pub(super) fn setvar_inputsearchdelay(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &str,
    value: &Option<String>,
) -> Outcome {
    match value {
        Some(v) => match v.parse::<u64>() {
            Ok(ms) if (100..=10_000).contains(&ms) => {
                app.prefs.input_search_delay_ms = ms;
                Ok((format!("INPUTSEARCHDELAY = {ms}"), true))
            }
            _ => Err("SETVAR: integer from 100 to 10000 required.".into()),
        },
        None => Ok((
            format!("INPUTSEARCHDELAY = {}", app.prefs.input_search_delay_ms),
            false,
        )),
    }
}

/// AUTOCOMPLETEMODE: bit 1 turns the command-line search on and bit 4
/// shows its list; the list shows when both are set. The other bits are
/// accepted and not stored.
pub(super) fn setvar_autocompletemode(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &str,
    value: &Option<String>,
) -> Outcome {
    match value {
        Some(v) => match v.parse::<u8>() {
            Ok(bits) => {
                let on = bits & 5 == 5;
                app.prefs.autocomplete = on;
                app.command_line.set_suggest_commands(on);
                Ok((format!("AUTOCOMPLETEMODE = {}", if on { 5 } else { 0 }), true))
            }
            _ => Err("SETVAR: integer from 0 to 255 required.".into()),
        },
        None => Ok((
            format!("AUTOCOMPLETEMODE = {}", if app.prefs.autocomplete { 5 } else { 0 }),
            false,
        )),
    }
}

/// CMDDESCRIPTIONS: 1 shows each command's description beside its name in
/// the command line's suggestion list, 0 shows the names only.
pub(super) fn setvar_cmddescriptions(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &str,
    value: &Option<String>,
) -> Outcome {
    match value {
        Some(v) => match parse_bool(v) {
            Some(on) => {
                app.prefs.command_descriptions = on;
                app.command_line.set_show_descriptions(on);
                Ok((format!("CMDDESCRIPTIONS = {}", on as i32), true))
            }
            None => Err("SETVAR: 0 or 1 required.".into()),
        },
        None => Ok((
            format!("CMDDESCRIPTIONS = {}", app.prefs.command_descriptions as i32),
            false,
        )),
    }
}

/// Master switch of the Quad cursor menu (F12 /
/// the status-bar QUAD field). 0/1 like any
/// boolean variable; the display options the menu
/// honours live in the settings, not the variable.
pub(super) fn setvar_quad(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &str,
    value: &Option<String>,
) -> Outcome {
    match &value {
        Some(v) => match parse_bool(v) {
            Some(on) => {
                app.prefs.quad = on;
                Ok((format!("QUAD = {}", on as i32), true))
            }
            None => Err("SETVAR: 0 or 1 required.".into()),
        },
        None => Ok((format!("QUAD = {}", app.prefs.quad as i32), false)),
    }
}

/// Columns the expanded quad lays out. The
/// variable keeps 2..=12: a value from outside
/// that range lands on the bounds so the quad
/// stays renderable, a non-integer is refused.
pub(super) fn setvar_quadwidth(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &str,
    value: &Option<String>,
) -> Outcome {
    match &value {
        Some(v) => match v.parse::<u8>() {
            Ok(width) => {
                let width = crate::app::settings::clamp_quad_width(width);
                app.prefs.quad_width = width;
                Ok((format!("QUADWIDTH = {width}"), true))
            }
            _ => Err(format!(
                "SETVAR: integer from {} to {} required.",
                crate::app::settings::QUAD_WIDTH_MIN,
                crate::app::settings::QUAD_WIDTH_MAX
            )),
        },
        None => Ok((format!("QUADWIDTH = {}", app.prefs.quad_width), false)),
    }
}

/// QUADCOMMANDLAUNCH: a right-click over an entity
/// without entering the quad launches the entity's
/// default command directly instead of only
/// clicking the icon.
pub(super) fn setvar_quadcommandlaunch(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &str,
    value: &Option<String>,
) -> Outcome {
    match &value {
        Some(v) => match parse_bool(v) {
            Some(on) => {
                app.prefs.quad_command_launch = on;
                Ok((format!("QUADCOMMANDLAUNCH = {}", on as i32), true))
            }
            None => Err("SETVAR: 0 or 1 required.".into()),
        },
        None => Ok((
            format!(
                "QUADCOMMANDLAUNCH = {}",
                app.prefs.quad_command_launch as i32
            ),
            false,
        )),
    }
}

/// CURSORSIZE.
pub(super) fn setvar_cursorsize(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &str,
    value: &Option<String>,
) -> Outcome {
    match &value {
        Some(v) => match v.parse::<i32>() {
            Ok(size) if (1..=100).contains(&size) => {
                app.prefs.cursor_size = size;
                Ok((format!("CURSORSIZE = {size}"), true))
            }
            _ => Err("SETVAR: integer from 1 to 100 required.".into()),
        },
        None => Ok((format!("CURSORSIZE = {}", app.prefs.cursor_size), false)),
    }
}

/// PICKADD / PICKAUTO / PICKDRAG / PICKFIRST.
pub(super) fn setvar_pickadd(
    app: &mut OpenCADStudio,
    _i: usize,
    name: &str,
    value: &Option<String>,
) -> Outcome {
    {
        let (current, max) = match name {
            "PICKADD" => (
                if app.prefs.pick_add {
                    1 + u8::from(app.prefs.pick_add_retains)
                } else {
                    0
                },
                2,
            ),
            "PICKAUTO" => (app.prefs.pick_auto, 7),
            "PICKDRAG" => (app.pick_drag_mode, 2),
            _ => (u8::from(app.prefs.pick_first), 1),
        };
        match &value {
            None => Ok((format!("{name} = {current}"), false)),
            Some(value) => match value.parse::<u8>() {
                Ok(value) if value <= max => {
                    match name {
                        "PICKADD" => {
                            app.prefs.pick_add = value != 0;
                            app.prefs.pick_add_retains = value == 2;
                        }
                        "PICKAUTO" => app.prefs.pick_auto = value,
                        "PICKDRAG" => app.pick_drag_mode = value,
                        _ => app.set_pick_first(value != 0),
                    }
                    Ok((format!("{name} = {value}"), true))
                }
                _ => Err(format!(
                    "{name}: integer from 0 to {max} required."
                )),
            },
        }
    }
}

/// INSUNITSDEFSOURCE and INSUNITSDEFTARGET: the units that inserted content
/// (SOURCE) and the current drawing (TARGET) are taken to have when their
/// INSUNITS is 0. 0 = no scale.
pub(super) fn setvar_insunitsdef(
    app: &mut OpenCADStudio,
    _i: usize,
    name: &str,
    value: &Option<String>,
) -> Outcome {
    use crate::modules::draw::defaults;
    let source = name == "INSUNITSDEFSOURCE";
    match &value {
        Some(v) => match v.trim().parse::<i16>() {
            Ok(code) if (0..=defaults::INSUNITS_DEF_MAX).contains(&code) => {
                if source {
                    app.prefs.insunits_def_source = code;
                    defaults::set_insunits_def_source(code);
                } else {
                    app.prefs.insunits_def_target = code;
                    defaults::set_insunits_def_target(code);
                }
                Ok((format!("{name} = {code}"), true))
            }
            _ => Err(format!(
                "{name}: integer from 0 to {} required.",
                defaults::INSUNITS_DEF_MAX
            )),
        },
        None => {
            let code = if source {
                defaults::get_insunits_def_source()
            } else {
                defaults::get_insunits_def_target()
            };
            Ok((format!("{name} = {code}"), false))
        }
    }
}

/// SCALEPICKMODE: 0 = a picked SCALE factor is the distance from the base
/// point; 1 = that distance over half the larger side of the selection.
pub(super) fn setvar_scalepickmode(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &str,
    value: &Option<String>,
) -> Outcome {
    match &value {
        Some(v) => match v.trim().parse::<u8>() {
            Ok(mode) if mode <= 1 => {
                app.prefs.scale_pick_mode = mode;
                crate::modules::draw::defaults::set_scale_pick_mode(mode);
                Ok((format!("SCALEPICKMODE = {mode}"), true))
            }
            _ => Err("SCALEPICKMODE: integer from 0 to 1 required.".into()),
        },
        None => Ok((
            format!("SCALEPICKMODE = {}", crate::modules::draw::defaults::get_scale_pick_mode()),
            false,
        )),
    }
}

/// PICKBOX.
pub(super) fn setvar_pickbox(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &str,
    value: &Option<String>,
) -> Outcome {
    match &value {
        Some(v) => match v.parse::<i32>() {
            Ok(size) if (0..=50).contains(&size) => {
                app.prefs.pick_box = size;
                Ok((format!("PICKBOX = {size}"), true))
            }
            _ => Err("SETVAR: integer from 0 to 50 required.".into()),
        },
        None => Ok((format!("PICKBOX = {}", app.prefs.pick_box), false)),
    }
}

/// APERTURE.
pub(super) fn setvar_aperture(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &str,
    value: &Option<String>,
) -> Outcome {
    {
        let (min, max) = (
            crate::snap::MIN_OSNAP_RADIUS_PX,
            crate::snap::MAX_OSNAP_RADIUS_PX,
        );
        match &value {
            Some(v) => match v.parse::<i32>() {
                Ok(px) if (min as i32..=max as i32).contains(&px) => {
                    app.snapper.osnap_radius_px = px as f32;
                    Ok((format!("APERTURE = {px}"), true))
                }
                _ => Err(format!(
                    "SETVAR: integer from {min} to {max} required."
                )),
            },
            None => Ok((
                format!("APERTURE = {}", app.snapper.osnap_radius_px),
                false,
            )),
        }
    }
}

/// MENUBAR.
pub(super) fn setvar_menubar(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &str,
    value: &Option<String>,
) -> Outcome {
    match value.as_deref() {
        Some(v @ ("0" | "1")) => {
            app.prefs.show_menu_bar = v == "1";
            Ok((format!("MENUBAR = {v}"), true))
        }
        Some(_) => Err("SETVAR: 0 or 1 required.".into()),
        None => Ok((
            format!("MENUBAR = {}", u8::from(app.prefs.show_menu_bar)),
            false,
        )),
    }
}

/// LINESMOOTHING: soft line edges (1) or sharp pixels (0), in every
/// drawing.
pub(super) fn setvar_linesmoothing(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &str,
    value: &Option<String>,
) -> Outcome {
    match value.as_deref() {
        Some(v @ ("0" | "1")) => {
            app.prefs.line_smoothing = v == "1";
            for tab in &mut app.tabs {
                tab.scene.display_settings.line_smoothing = app.prefs.line_smoothing;
            }
            Ok((format!("LINESMOOTHING = {v}"), true))
        }
        Some(_) => Err("SETVAR: 0 or 1 required.".into()),
        None => Ok((
            format!("LINESMOOTHING = {}", u8::from(app.prefs.line_smoothing)),
            false,
        )),
    }
}

/// STATUSBAR.
pub(super) fn setvar_statusbar(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &str,
    value: &Option<String>,
) -> Outcome {
    match value.as_deref() {
        Some(v @ ("0" | "1")) => {
            app.prefs.status_bar_hidden = v == "0";
            Ok((format!("STATUSBAR = {v}"), true))
        }
        Some(_) => Err("SETVAR: 0 or 1 required.".into()),
        None => Ok((
            format!("STATUSBAR = {}", u8::from(!app.prefs.status_bar_hidden)),
            false,
        )),
    }
}

/// TOOLBUTTONSIZE: the tool button size of the current workspace's
/// toolbars, 0 small (16), 1 large (24) or 2 extra large (32).
pub(super) fn setvar_toolbuttonsize(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &str,
    value: &Option<String>,
) -> Outcome {
    match value.as_deref() {
        Some(v) => match v
            .trim()
            .parse::<i64>()
            .ok()
            .and_then(crate::ui::cui::ButtonSize::from_index)
        {
            Some(size) => {
                app.set_toolbar_button_size(size);
                Ok((format!("TOOLBUTTONSIZE = {}", size.index()), true))
            }
            None => Err("SETVAR: 0, 1 or 2 required.".into()),
        },
        None => Ok((
            format!("TOOLBUTTONSIZE = {}", app.toolbar_button_size().index()),
            false,
        )),
    }
}

/// LOCKUI: bit 1 docked toolbars, 2 docked windows, 4 floating toolbars,
/// 8 floating windows; a negative value suspends the lock.
pub(super) fn setvar_lockui(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &str,
    value: &Option<String>,
) -> Outcome {
    match value.as_deref() {
        Some(v) => match v.trim().parse::<i16>() {
            Ok(n) if (-15..=15).contains(&n) => {
                app.prefs.lockui = n;
                Ok((format!("LOCKUI = {n}"), true))
            }
            _ => Err("SETVAR: a value from -15 to 15 required.".into()),
        },
        None => Ok((format!("LOCKUI = {}", app.prefs.lockui), false)),
    }
}

/// WSAUTOSAVE: 1 keeps the panels, menu bar and ribbon in the workspace
/// left on a switch; 0 leaves it as saved.
pub(super) fn setvar_wsautosave(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &str,
    value: &Option<String>,
) -> Outcome {
    match value.as_deref().map(str::trim) {
        Some(v @ ("0" | "1")) => {
            app.prefs.ws_autosave = v == "1";
            Ok((format!("WSAUTOSAVE = {v}"), true))
        }
        Some(_) => Err("SETVAR: 0 or 1 required.".into()),
        None => Ok((
            format!("WSAUTOSAVE = {}", u8::from(app.prefs.ws_autosave)),
            false,
        )),
    }
}

/// HPASSOC.
pub(super) fn setvar_hpassoc(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &str,
    value: &Option<String>,
) -> Outcome {
    match value.as_deref() {
        Some(v @ ("0" | "1")) => {
            app.prefs.hatch_associative = v == "1";
            Ok((format!("HPASSOC = {v}"), true))
        }
        Some(_) => Err("SETVAR: 0 or 1 required.".into()),
        None => Ok((
            format!("HPASSOC = {}", u8::from(app.prefs.hatch_associative)),
            false,
        )),
    }
}

/// XREFNOTIFY: 0 off, 1 and 2 report changed references.
pub(super) fn setvar_xrefnotify(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &str,
    value: &Option<String>,
) -> Outcome {
    match value.as_deref().map(|v| v.trim().parse::<u8>()) {
        Some(Ok(v @ 0..=2)) => {
            app.prefs.xref_notify = v;
            Ok((format!("XREFNOTIFY = {v}"), true))
        }
        Some(_) => Err("SETVAR: 0, 1 or 2 required.".into()),
        None => Ok((format!("XREFNOTIFY = {}", app.prefs.xref_notify), false)),
    }
}

/// XNOTIFYTIME: minutes between the checks for changed references.
pub(super) fn setvar_xnotifytime(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &str,
    value: &Option<String>,
) -> Outcome {
    match value.as_deref().map(|v| v.trim().parse::<u32>()) {
        Some(Ok(v @ 1..=10080)) => {
            app.prefs.xref_notify_minutes = v;
            Ok((format!("XNOTIFYTIME = {v}"), true))
        }
        Some(_) => Err("SETVAR: 1 to 10080 required.".into()),
        None => Ok((format!("XNOTIFYTIME = {}", app.prefs.xref_notify_minutes), false)),
    }
}

/// HPGAPTOL.
pub(super) fn setvar_hpgaptol(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &str,
    value: &Option<String>,
) -> Outcome {
    {
        let max = crate::modules::draw::draw::hatch::MAX_GAP_TOLERANCE;
        match value.as_deref().map(|v| v.replace(',', ".").parse::<f64>()) {
            Some(Ok(v)) if (0.0..=max).contains(&v) => {
                app.prefs.hatch_gap_tolerance = v;
                Ok((format!("HPGAPTOL = {}", prompt_values::length(v)), true))
            }
            Some(_) => {
                Err(format!("SETVAR: value must be between 0 and {max}."))
            }
            None => Ok((
                format!(
                    "HPGAPTOL = {}",
                    prompt_values::length(app.prefs.hatch_gap_tolerance)
                ),
                false,
            )),
        }
    }
}

/// CURSORTYPE.
pub(super) fn setvar_cursortype(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &str,
    value: &Option<String>,
) -> Outcome {
    match &value {
        Some(v) => match v.as_str() {
            "0" => {
                app.prefs.cursor_type =
                    crate::app::settings::CursorType::Crosshair;
                Ok(("CURSORTYPE = 0".to_string(), true))
            }
            "1" => {
                app.prefs.cursor_type =
                    crate::app::settings::CursorType::Pointer;
                Ok(("CURSORTYPE = 1".to_string(), true))
            }
            _ => Err("SETVAR: 0 or 1 required.".into()),
        },
        None => Ok((
            format!(
                "CURSORTYPE = {}",
                i32::from(
                    app.prefs.cursor_type
                        == crate::app::settings::CursorType::Pointer
                )
            ),
            false,
        )),
    }
}

/// COLORTHEME.
pub(super) fn setvar_colortheme(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &str,
    value: &Option<String>,
) -> Outcome {
    match &value {
        Some(v) => match v.as_str() {
            "0" => {
                if app.theme.ui_theme.name == "Custom" {
                    app.theme.saved_custom_palette = Some(app.theme.ui_theme.palette);
                }
                app.theme.ui_theme.name = iced::Theme::Dark.to_string();
                app.theme.ui_theme.palette =
                    crate::app::config::UiThemePalette::from_iced(
                        iced::Theme::Dark.seed(),
                    );
                app.theme.theme_color_inputs =
                    app.theme.ui_theme.palette.hex_values();
                app.theme.active_theme = iced::Theme::Dark;
                app.sync_model_space_theme(true);
                Ok(("COLORTHEME = 0 (Dark)".to_string(), true))
            }
            "1" => {
                if app.theme.ui_theme.name == "Custom" {
                    app.theme.saved_custom_palette = Some(app.theme.ui_theme.palette);
                }
                app.theme.ui_theme.name = iced::Theme::Light.to_string();
                app.theme.ui_theme.palette =
                    crate::app::config::UiThemePalette::from_iced(
                        iced::Theme::Light.seed(),
                    );
                app.theme.theme_color_inputs =
                    app.theme.ui_theme.palette.hex_values();
                app.theme.active_theme = iced::Theme::Light;
                app.sync_model_space_theme(true);
                Ok(("COLORTHEME = 1 (Light)".to_string(), true))
            }
            _ => Err("SETVAR: 0 (Dark) or 1 (Light) required.".into()),
        },
        None => {
            let bg = app.theme.ui_theme.palette.background;
            let lum = 0.299 * (bg[0] as f32)
                + 0.587 * (bg[1] as f32)
                + 0.114 * (bg[2] as f32);
            let code = if lum > 128.0 { 1 } else { 0 };
            Ok((
                format!("COLORTHEME = {code} ({})", app.theme.ui_theme.name),
                false,
            ))
        }
    }
}
