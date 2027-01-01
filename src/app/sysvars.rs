//! The system variables kept in the application's settings rather than in
//! the drawing: the view, selection, grip, cursor and command-line options.
//! SETVAR reads and writes them through this table; each row names the
//! variables and the function that answers for them.

use ocs_model::entities::header_vars::parse_bool;
use super::*;
use crate::entities::prompt_values;
use crate::ui::messages::StatusBarMsg;
use crate::ui::messages::RenderMenuMsg;

/// What SETVAR says about a variable, and whether the value changed (or the
/// refusal to show).
pub(crate) type Outcome = Result<(String, bool), String>;

/// Variables kept in the application's settings, and who answers for them.
pub(crate) struct AppVar {
    pub names: &'static [&'static str],
    pub run: fn(&mut OpenCADStudio, usize, &String, &Option<String>) -> Outcome,
}

/// The application-setting variables SETVAR reads and writes.
pub(crate) const APP_VARS: &[AppVar] = &[
    AppVar {
        names: &["DYNMODE"],
        run: setvar_dynmode,
    },
    AppVar {
        names: &["DYNPIFORMAT", "DYNPICOORDS", "DYNPIVIS", "DYNPROMPT"],
        run: setvar_dynpiformat,
    },
    AppVar {
        names: &["DYNDIGRIP", "DYNDIVIS"],
        run: setvar_dyndigrip,
    },
    AppVar {
        names: &["ZOOMWHEEL"],
        run: setvar_zoomwheel,
    },
    AppVar {
        names: &["PLANLOCK"],
        run: setvar_planlock,
    },
    AppVar {
        names: &["SELECTIONMODES"],
        run: setvar_selectionmodes,
    },
    AppVar {
        names: &["LINETYPE3DPLINE"],
        run: setvar_linetype_3d_pline,
    },
    AppVar {
        names: &["OSOPTIONS"],
        run: setvar_osoptions,
    },
    AppVar {
        names: &["LWDEFAULT"],
        run: setvar_lwdefault,
    },
    AppVar {
        names: &["REBUILD2DCV", "REBUILD2DDEGREE", "REBUILD2DOPTION"],
        run: setvar_rebuild_2d,
    },
    AppVar {
        names: &["GEOMAPMODE"],
        run: setvar_geomapmode,
    },
    AppVar {
        names: &["MBUTTONPAN"],
        run: setvar_mbuttonpan,
    },
    AppVar {
        names: &["ZOOMFACTOR"],
        run: setvar_zoomfactor,
    },
    AppVar {
        names: &["SHORTCUTMENU"],
        run: setvar_shortcutmenu,
    },
    AppVar {
        names: &["SHORTCUTMENUDURATION"],
        run: setvar_shortcutmenuduration,
    },
    AppVar {
        names: &["INPUTSEARCHDELAY"],
        run: setvar_inputsearchdelay,
    },
    AppVar {
        names: &["AUTOCOMPLETEMODE"],
        run: setvar_autocompletemode,
    },
    AppVar {
        names: &["CMDDESCRIPTIONS"],
        run: setvar_cmddescriptions,
    },
    AppVar {
        names: &["QUAD"],
        run: setvar_quad,
    },
    AppVar {
        names: &["QUADWIDTH"],
        run: setvar_quadwidth,
    },
    AppVar {
        names: &["QUADCOMMANDLAUNCH"],
        run: setvar_quadcommandlaunch,
    },
    AppVar {
        names: &["CURSORSIZE"],
        run: setvar_cursorsize,
    },
    AppVar {
        names: &["LINESMOOTHING"],
        run: setvar_linesmoothing,
    },
    AppVar {
        names: &["PICKADD", "PICKAUTO", "PICKDRAG", "PICKFIRST"],
        run: setvar_pickadd,
    },
    AppVar {
        names: &["SCALEPICKMODE"],
        run: setvar_scalepickmode,
    },
    AppVar {
        names: &["INSUNITSDEFSOURCE", "INSUNITSDEFTARGET"],
        run: setvar_insunitsdef,
    },
    AppVar {
        names: &["PICKBOX"],
        run: setvar_pickbox,
    },
    AppVar {
        names: &["APERTURE"],
        run: setvar_aperture,
    },
    AppVar {
        names: &["MENUBAR"],
        run: setvar_menubar,
    },
    AppVar {
        names: &["STATUSBAR"],
        run: setvar_statusbar,
    },
    AppVar {
        names: &["TOOLBUTTONSIZE"],
        run: setvar_toolbuttonsize,
    },
    AppVar {
        names: &["LOCKUI"],
        run: setvar_lockui,
    },
    AppVar {
        names: &["WSAUTOSAVE"],
        run: setvar_wsautosave,
    },
    AppVar {
        names: &["HPASSOC"],
        run: setvar_hpassoc,
    },
    AppVar {
        names: &["XREFNOTIFY"],
        run: setvar_xrefnotify,
    },
    AppVar {
        names: &["XNOTIFYTIME"],
        run: setvar_xnotifytime,
    },
    AppVar {
        names: &["HPGAPTOL"],
        run: setvar_hpgaptol,
    },
    AppVar {
        names: &["CURSORTYPE"],
        run: setvar_cursortype,
    },
    AppVar {
        names: &["COLORTHEME"],
        run: setvar_colortheme,
    },
    AppVar {
        names: &["SELECTIONAREA"],
        run: setvar_selectionarea,
    },
    AppVar {
        names: &["SELECTIONAREAOPACITY"],
        run: setvar_selectionareaopacity,
    },
    AppVar {
        names: &["VPHIGHLIGHT"],
        run: setvar_vphighlight,
    },
    AppVar {
        names: &["VPHIGHLIGHTOPACITY"],
        run: setvar_vphighlightopacity,
    },
    AppVar {
        names: &["SELECTIONEFFECT"],
        run: setvar_selectioneffect,
    },
    AppVar {
        names: &["SELECTIONEFFECTCOLOR"],
        run: setvar_selectioneffectcolor,
    },
    AppVar {
        names: &["VSEDGECOLOR"],
        run: setvar_vsedgecolor,
    },
    AppVar {
        names: &["VSEDGESMOOTH"],
        run: setvar_vsedgesmooth,
    },
    AppVar {
        names: &["VSOCCLUDEDEDGES"],
        run: setvar_vsoccludededges,
    },
    AppVar {
        names: &["HPDLGMODE"],
        run: setvar_hpdlgmode,
    },
    AppVar {
        names: &["COMPARETOLERANCE"],
        run: setvar_comparetolerance,
    },
    AppVar {
        names: &["WINDOWSAREACOLOR", "WINDOWAREACOLOR"],
        run: setvar_windowsareacolor,
    },
    AppVar {
        names: &["CROSSINGAREACOLOR"],
        run: setvar_crossingareacolor,
    },
    AppVar {
        names: &["SELECTIONPREVIEW"],
        run: setvar_selectionpreview,
    },
    AppVar {
        names: &["SELECTIONPREVIEWLIMIT"],
        run: setvar_selectionpreviewlimit,
    },
    AppVar {
        names: &["ROLLOVERTIPS", "ROLLOVEROPACITY", "ROLLOVERSELECTIONSET", "ROLLOVERPARAMS"],
        run: crate::app::property_box_vars::setvar_rollover,
    },
    AppVar {
        names: &["PREVIEWFILTER"],
        run: setvar_previewfilter,
    },
    AppVar {
        names: &["BINDTYPE"],
        run: setvar_bindtype,
    },
    AppVar {
        names: &["GRIPSIZE"],
        run: setvar_gripsize,
    },
    AppVar {
        names: &["GRIPOBJLIMIT"],
        run: setvar_gripobjlimit,
    },
    AppVar {
        names: &["GRIPCOLOR"],
        run: setvar_gripcolor,
    },
    AppVar {
        names: &["GRIPHOT"],
        run: setvar_griphot,
    },
    AppVar {
        names: &["GRIPHOVER"],
        run: setvar_griphover,
    },
    AppVar {
        names: &["SNAPANG"],
        run: setvar_snapang,
    },
    AppVar {
        names: &["CLIPROMPTLINES"],
        run: setvar_clipromptlines,
    },
    AppVar {
        names: &["COMMANDLINEOPACITY"],
        run: setvar_commandlineopacity,
    },
    AppVar {
        names: &["NAVVCUBEOPACITY"],
        run: setvar_navvcubeopacity,
    },
    AppVar {
        names: &["NAVVCUBEORIENT"],
        run: setvar_navvcubeorient,
    },
    AppVar {
        names: &["COMMANDLINEFADETIME"],
        run: setvar_commandlinefadetime,
    },
    AppVar {
        names: &["COMPARECOLORADDED", "COMPARECOLORREMOVED", "COMPARECOLORMODIFIED"],
        run: setvar_comparecoloradded,
    },
    AppVar {
        names: &["TEXTFILL"],
        run: setvar_textfill,
    },
    AppVar {
        names: &["ANGBASE"],
        run: setvar_angbase,
    },
    AppVar {
        names: &["SPLFRAME"],
        run: setvar_splframe,
    },
    AppVar {
        names: &["DELOBJ"],
        run: setvar_delobj,
    },
    AppVar {
        names: &["ISOLINES"],
        run: setvar_isolines,
    },
    AppVar {
        names: &["ATTMODE"],
        run: setvar_attmode,
    },
    AppVar {
        names: &["OSMODE"],
        run: setvar_osmode,
    },
    AppVar {
        names: &["SURFTYPE"],
        run: setvar_surftype,
    },
    AppVar {
        names: &["CMLJUST"],
        run: setvar_cmljust,
    },
    AppVar {
        names: &["CMLSCALE"],
        run: setvar_cmlscale,
    },
    AppVar {
        names: &["CMLSTYLE"],
        run: setvar_cmlstyle,
    },
    AppVar {
        names: &["SKETCHINC"],
        run: setvar_sketchinc,
    },
    AppVar {
        names: &["SKPOLY"],
        run: setvar_skpoly,
    },
    AppVar {
        names: &["SKTOLERANCE"],
        run: setvar_sktolerance,
    },
    AppVar {
        names: &["CLAYER"],
        run: setvar_clayer,
    },
    AppVar {
        names: &["CELTYPE"],
        run: setvar_celtype,
    },
    AppVar {
        names: &["TEXTSTYLE"],
        run: setvar_textstyle,
    },
];

/// The application-setting variable called `name` (upper case), if it is one.
pub(crate) fn find(name: &str) -> Option<&'static AppVar> {
    APP_VARS.iter().find(|var| var.names.contains(&name))
}

/// DYNMODE.
fn setvar_dynmode(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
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
fn setvar_dynpiformat(
    app: &mut OpenCADStudio,
    _i: usize,
    name: &String,
    value: &Option<String>,
) -> Outcome {
    {
        let flag = match name.as_str() {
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
fn setvar_dyndigrip(
    app: &mut OpenCADStudio,
    _i: usize,
    name: &String,
    value: &Option<String>,
) -> Outcome {
    let (setting, max) = match name.as_str() {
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
fn setvar_zoomwheel(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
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
fn setvar_planlock(
    app: &mut OpenCADStudio,
    i: usize,
    _name: &String,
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
fn setvar_rebuild_2d(
    app: &mut OpenCADStudio,
    _i: usize,
    name: &String,
    value: &Option<String>,
) -> Outcome {
    let (slot, range) = match name.as_str() {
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
fn setvar_linetype_3d_pline(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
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
fn setvar_osoptions(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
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
fn setvar_lwdefault(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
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

fn setvar_geomapmode(app: &mut OpenCADStudio, i: usize, _name: &String, value: &Option<String>) -> Outcome {
    match value {
        Some(_) => Err("SETVAR: GEOMAPMODE is read-only here — use the GEOMAP command.".into()),
        None => Ok((format!("GEOMAPMODE = {}", app.tabs[i].scene.geo_map_mode().number()), false)),
    }
}

fn setvar_mbuttonpan(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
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
fn setvar_zoomfactor(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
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
fn setvar_shortcutmenu(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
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
fn setvar_shortcutmenuduration(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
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

fn setvar_inputsearchdelay(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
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
fn setvar_autocompletemode(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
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
fn setvar_cmddescriptions(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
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
fn setvar_quad(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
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
fn setvar_quadwidth(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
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
fn setvar_quadcommandlaunch(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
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
fn setvar_cursorsize(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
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
fn setvar_pickadd(
    app: &mut OpenCADStudio,
    _i: usize,
    name: &String,
    value: &Option<String>,
) -> Outcome {
    {
        let (current, max) = match name.as_str() {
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
                    match name.as_str() {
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
fn setvar_insunitsdef(
    app: &mut OpenCADStudio,
    _i: usize,
    name: &String,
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
fn setvar_scalepickmode(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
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
fn setvar_pickbox(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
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
fn setvar_aperture(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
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
fn setvar_menubar(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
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
fn setvar_linesmoothing(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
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
fn setvar_statusbar(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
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
fn setvar_toolbuttonsize(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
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
fn setvar_lockui(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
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
fn setvar_wsautosave(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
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
fn setvar_hpassoc(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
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
fn setvar_xrefnotify(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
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
fn setvar_xnotifytime(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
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
fn setvar_hpgaptol(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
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
fn setvar_cursortype(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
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
fn setvar_colortheme(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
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

/// SELECTIONAREA.
fn setvar_selectionarea(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
    value: &Option<String>,
) -> Outcome {
    match &value {
        Some(v) => match v.as_str() {
            "0" => {
                app.theme.model_space.selection_area = false;
                app.sync_model_space_theme(false);
                Ok(("SELECTIONAREA = 0".to_string(), true))
            }
            "1" => {
                app.theme.model_space.selection_area = true;
                app.sync_model_space_theme(false);
                Ok(("SELECTIONAREA = 1".to_string(), true))
            }
            _ => Err("SETVAR: 0 or 1 required.".into()),
        },
        None => Ok((
            format!(
                "SELECTIONAREA = {}",
                if app.theme.model_space.selection_area {
                    1
                } else {
                    0
                }
            ),
            false,
        )),
    }
}

/// SELECTIONAREAOPACITY.
fn setvar_selectionareaopacity(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
    value: &Option<String>,
) -> Outcome {
    match &value {
        Some(v) => match v.parse::<u8>() {
            Ok(op) if op <= 100 => {
                app.theme.model_space.selection_opacity = op;
                app.sync_model_space_theme(false);
                Ok((format!("SELECTIONAREAOPACITY = {op}"), true))
            }
            _ => Err("SETVAR: integer from 0 to 100 required.".into()),
        },
        None => Ok((
            format!(
                "SELECTIONAREAOPACITY = {}",
                app.theme.model_space.selection_opacity
            ),
            false,
        )),
    }
}

/// VPHIGHLIGHT.
fn setvar_vphighlight(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
    value: &Option<String>,
) -> Outcome {
    match &value {
        Some(v) => {
            let on = match v.to_uppercase().as_str() {
                "0" | "OFF" => Some(false),
                "1" | "ON" => Some(true),
                "T" | "TOGGLE" => {
                    Some(!app.theme.model_space.viewport_hover_highlight)
                }
                _ => None,
            };
            match on {
                Some(on) => {
                    app.theme.model_space.viewport_hover_highlight = on;
                    Ok((format!("VPHIGHLIGHT = {}", on as u8), true))
                }
                None => Err("SETVAR: 0 or 1 required.".into()),
            }
        }
        None => Ok((
            format!(
                "VPHIGHLIGHT = {}",
                app.theme.model_space.viewport_hover_highlight as u8
            ),
            false,
        )),
    }
}

/// VPHIGHLIGHTOPACITY.
fn setvar_vphighlightopacity(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
    value: &Option<String>,
) -> Outcome {
    match &value {
        Some(v) => match v.parse::<u8>() {
            Ok(op) if op <= 100 => {
                app.theme.model_space.viewport_hover_opacity = op;
                Ok((format!("VPHIGHLIGHTOPACITY = {op}"), true))
            }
            _ => Err("SETVAR: integer from 0 to 100 required.".into()),
        },
        None => Ok((
            format!(
                "VPHIGHLIGHTOPACITY = {}",
                app.theme.model_space.viewport_hover_opacity
            ),
            false,
        )),
    }
}

/// SELECTIONEFFECT.
fn setvar_selectioneffect(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
    value: &Option<String>,
) -> Outcome {
    match &value {
        Some(v) => match v.as_str() {
            "0" => {
                app.theme.model_space.selection_effect = false;
                app.sync_model_space_theme(false);
                Ok(("SELECTIONEFFECT = 0".to_string(), true))
            }
            "1" => {
                app.theme.model_space.selection_effect = true;
                app.sync_model_space_theme(false);
                Ok(("SELECTIONEFFECT = 1".to_string(), true))
            }
            _ => Err("SETVAR: 0 or 1 required.".into()),
        },
        None => Ok((
            format!(
                "SELECTIONEFFECT = {}",
                if app.theme.model_space.selection_effect {
                    1
                } else {
                    0
                }
            ),
            false,
        )),
    }
}

/// SELECTIONEFFECTCOLOR.
fn setvar_selectioneffectcolor(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
    value: &Option<String>,
) -> Outcome {
    {
        match &value {
            Some(v) => match v.parse::<u8>() {
                Ok(color) => {
                    app.theme.model_space.selection_highlight_color = color;
                    app.theme.model_space.selection_highlight_rgb = None;
                    app.sync_model_space_theme(false);
                    Ok((format!("SELECTIONEFFECTCOLOR = {color}"), true))
                }
                _ => Err("SETVAR: integer from 0 (Theme) to 255 required."
                    .into()),
            },
            None => Ok((
                format!(
                    "SELECTIONEFFECTCOLOR = {}",
                    app.theme.model_space.selection_highlight_color
                ),
                false,
            )),
        }
    }
}

/// An index, a colour name or R,G,B; BLACK (or 0)
/// goes back to the default black edges.
fn setvar_vsedgecolor(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
    value: &Option<String>,
) -> Outcome {
    {
        let shown = |rgb: Option<[u8; 3]>| match rgb {
            Some([r, g, b]) => format!("{r},{g},{b}"),
            None => "BLACK".to_string(),
        };
        match &value {
            Some(v) => match parse_edge_color(v) {
                Some(rgb) => {
                    app.theme.model_space.edge_color = rgb;
                    app.sync_model_space_theme(false);
                    Ok((format!("VSEDGECOLOR = {}", shown(rgb)), true))
                }
                None => {
                    Err("SETVAR: a colour index, name or R,G,B required."
                        .into())
                }
            },
            None => Ok((
                format!(
                    "VSEDGECOLOR = {}",
                    shown(app.theme.model_space.edge_color)
                ),
                false,
            )),
        }
    }
}

/// The crease angle (0–180°) below which mesh
/// edges are not drawn in shaded-with-edges modes.
fn setvar_vsedgesmooth(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
    value: &Option<String>,
) -> Outcome {
    match &value {
        Some(v) => match v.trim().parse::<f32>() {
            Ok(angle) if (0.0..=180.0).contains(&angle) => {
                app.theme.model_space.edge_smooth = angle;
                app.sync_model_space_theme(false);
                Ok((format!("VSEDGESMOOTH = {angle}"), true))
            }
            _ => Err("SETVAR: a value from 0 to 180 required.".into()),
        },
        None => Ok((
            format!("VSEDGESMOOTH = {}", app.theme.model_space.edge_smooth),
            false,
        )),
    }
}

/// Edges behind faces in the Hidden style: 0 off,
/// 1 dashed.
fn setvar_vsoccludededges(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
    value: &Option<String>,
) -> Outcome {
    match value.as_deref().map(str::trim) {
        Some(v @ ("0" | "1")) => {
            app.theme.model_space.occluded_edges = v == "1";
            app.sync_model_space_theme(false);
            Ok((format!("VSOCCLUDEDEDGES = {v}"), true))
        }
        Some(_) => Err("SETVAR: 0 or 1 required.".into()),
        None => Ok((
            format!(
                "VSOCCLUDEDEDGES = {}",
                u8::from(app.theme.model_space.occluded_edges)
            ),
            false,
        )),
    }
}

/// HPDLGMODE.
fn setvar_hpdlgmode(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
    value: &Option<String>,
) -> Outcome {
    match &value {
        Some(v) => match v.trim().parse::<u8>() {
            Ok(mode) if mode <= 2 => {
                app.theme.model_space.hatch_dialog_mode = mode;
                Ok((format!("HPDLGMODE = {mode}"), true))
            }
            _ => Err("SETVAR: 0, 1 or 2 required.".into()),
        },
        None => Ok((
            format!("HPDLGMODE = {}", app.theme.model_space.hatch_dialog_mode),
            false,
        )),
    }
}

/// COMPARETOLERANCE.
fn setvar_comparetolerance(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
    value: &Option<String>,
) -> Outcome {
    match &value {
        Some(v) => match v.trim().parse::<f64>() {
            Ok(tolerance) if tolerance > 0.0 && tolerance.is_finite() => {
                app.theme.model_space.compare_tolerance = tolerance;
                Ok((
                    format!("COMPARETOLERANCE = {}", prompt_values::length(tolerance)),
                    true,
                ))
            }
            _ => Err("SETVAR: a positive number required.".into()),
        },
        None => Ok((
            format!(
                "COMPARETOLERANCE = {}",
                prompt_values::length(app.theme.model_space.compare_tolerance)
            ),
            false,
        )),
    }
}

/// WINDOWSAREACOLOR / WINDOWAREACOLOR.
fn setvar_windowsareacolor(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
    value: &Option<String>,
) -> Outcome {
    {
        match &value {
            Some(v) => match v.parse::<u8>() {
                Ok(color) => {
                    app.theme.model_space.selection_window_color = color;
                    app.sync_model_space_theme(false);
                    Ok((format!("WINDOWSAREACOLOR = {color}"), true))
                }
                _ => Err("SETVAR: integer from 0 (Theme) to 255 required."
                    .into()),
            },
            None => Ok((
                format!(
                    "WINDOWSAREACOLOR = {}",
                    app.theme.model_space.selection_window_color
                ),
                false,
            )),
        }
    }
}

/// CROSSINGAREACOLOR.
fn setvar_crossingareacolor(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
    value: &Option<String>,
) -> Outcome {
    {
        match &value {
            Some(v) => match v.parse::<u8>() {
                Ok(color) => {
                    app.theme.model_space.selection_crossing_color = color;
                    app.sync_model_space_theme(false);
                    Ok((format!("CROSSINGAREACOLOR = {color}"), true))
                }
                _ => Err("SETVAR: integer from 0 (Theme) to 255 required."
                    .into()),
            },
            None => Ok((
                format!(
                    "CROSSINGAREACOLOR = {}",
                    app.theme.model_space.selection_crossing_color
                ),
                false,
            )),
        }
    }
}

/// BINDTYPE.
fn setvar_bindtype(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
    value: &Option<String>,
) -> Outcome {
    match &value {
        Some(v) => match v.parse::<u8>() {
            Ok(kind @ 0..=1) => {
                app.prefs.bind_type = kind;
                Ok((format!("BINDTYPE = {kind}"), true))
            }
            _ => Err("SETVAR: integer from 0 to 1 required.".into()),
        },
        None => Ok((format!("BINDTYPE = {}", app.prefs.bind_type), false)),
    }
}

/// PREVIEWFILTER.
fn setvar_previewfilter(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
    value: &Option<String>,
) -> Outcome {
    match &value {
        Some(v) => match v.parse::<u8>() {
            Ok(bits @ 0..=63) => {
                app.theme.model_space.preview_filter = bits;
                Ok((format!("PREVIEWFILTER = {bits}"), true))
            }
            _ => Err("SETVAR: integer from 0 to 63 required.".into()),
        },
        None => Ok((
            format!("PREVIEWFILTER = {}", app.theme.model_space.preview_filter),
            false,
        )),
    }
}

/// SELECTIONPREVIEW.
fn setvar_selectionpreview(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
    value: &Option<String>,
) -> Outcome {
    match &value {
        Some(v) => match v.parse::<u8>() {
            Ok(mode @ 0..=3) => {
                app.theme.model_space.selection_preview = mode;
                Ok((format!("SELECTIONPREVIEW = {mode}"), true))
            }
            _ => Err("SETVAR: integer from 0 to 3 required.".into()),
        },
        None => Ok((
            format!(
                "SELECTIONPREVIEW = {}",
                app.theme.model_space.selection_preview
            ),
            false,
        )),
    }
}

/// SELECTIONPREVIEWLIMIT.
fn setvar_selectionpreviewlimit(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
    value: &Option<String>,
) -> Outcome {
    match &value {
        Some(v) => match v.parse::<u32>() {
            Ok(limit) => {
                app.theme.model_space.selection_preview_limit = limit;
                Ok((format!("SELECTIONPREVIEWLIMIT = {limit}"), true))
            }
            _ => Err("SETVAR: non-negative integer required.".into()),
        },
        None => Ok((
            format!("SELECTIONPREVIEWLIMIT = {}", app.theme.model_space.selection_preview_limit),
            false,
        )),
    }
}

/// GRIPSIZE.
fn setvar_gripsize(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
    value: &Option<String>,
) -> Outcome {
    match &value {
        Some(v) => match v.parse::<u8>() {
            Ok(size @ 1..=25) => {
                app.theme.model_space.grip_size = size;
                app.sync_model_space_theme(false);
                Ok((format!("GRIPSIZE = {size}"), true))
            }
            _ => Err("SETVAR: integer from 1 to 25 required.".into()),
        },
        None => Ok((
            format!("GRIPSIZE = {}", app.theme.model_space.grip_size),
            false,
        )),
    }
}

// The ribbon's filter buttons: each turns one kind of SELECTIONMODES on or
// off and leaves a running command running.
inventory::submit!(super::commands::AppTransparentFamily {
    dispatch: |app, cmd, _| {
        let bit = match cmd.trim_start_matches(['_', '.']) {
            "SELECTIONMODES_EDGES" => 1,
            "SELECTIONMODES_FACES" => 2,
            "SELECTIONMODES_AREAS" => 4,
            "SELECTIONMODES_VERTICES" => 8,
            _ => return None,
        };
        Some(app.update(Message::StatusBar(StatusBarMsg::ToggleSubObjectPicks(bit))))
    },
});

// The customization file's commands for what a key of OCS does (Coordinates,
// Object Snap On/Off, Dynamic UCS On/Off, Selection Cycling On/Off, Next
// Viewport), on a button or a key: also while a command runs.
inventory::submit!(super::commands::AppTransparentFamily {
    dispatch: |app, cmd, _| {
        let action = cmd.trim_start_matches(['_', '.']);
        [
            "CYCLECOORDS",
            "TOGGLEOSNAP",
            "TOGGLEDUCS",
            "TOGGLESELECTIONCYCLING",
            "NEXTVIEWPORT",
        ]
        .contains(&action)
        .then(|| app.run_action(action))
    },
});

/// SELECTIONMODES: the parts of objects a Ctrl+click picks.
fn setvar_selectionmodes(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
    value: &Option<String>,
) -> Outcome {
    let Some(value) = value else {
        return Ok((format!("SELECTIONMODES = {}", app.prefs.sub_modes().0), false));
    };
    match value.trim().parse::<u8>() {
        Ok(modes @ 0..=crate::scene::SubModes::ALL) => {
            app.prefs.selection_modes = modes;
            Ok((format!("SELECTIONMODES = {modes}"), true))
        }
        _ => Err("SETVAR: SELECTIONMODES requires an integer from 0 to 15.".into()),
    }
}

/// GRIPOBJLIMIT.
fn setvar_gripobjlimit(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
    value: &Option<String>,
) -> Outcome {
    match &value {
        Some(v) => match v.parse::<i32>() {
            Ok(limit @ 0..=32767) => {
                app.prefs.grip_object_limit = limit;
                Ok((format!("GRIPOBJLIMIT = {limit}"), true))
            }
            _ => Err(
                "SETVAR: integer from 0 to 32767 required (0 = no limit)."
                    .into(),
            ),
        },
        None => Ok((
            format!("GRIPOBJLIMIT = {}", app.prefs.grip_object_limit),
            false,
        )),
    }
}

/// GRIPCOLOR.
fn setvar_gripcolor(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
    value: &Option<String>,
) -> Outcome {
    {
        match &value {
            Some(v) => match v.parse::<u8>() {
                Ok(color) => {
                    app.theme.model_space.grip_color = color;
                    app.theme.model_space.grip_rgb = None;
                    app.sync_model_space_theme(false);
                    Ok((format!("GRIPCOLOR = {color}"), true))
                }
                _ => Err("SETVAR: integer from 0 (Theme) to 255 required."
                    .into()),
            },
            None => Ok((
                format!("GRIPCOLOR = {}", app.theme.model_space.grip_color),
                false,
            )),
        }
    }
}

/// GRIPHOT.
fn setvar_griphot(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
    value: &Option<String>,
) -> Outcome {
    match &value {
        Some(v) => {
            match v.parse::<u8>() {
                Ok(color) => {
                    app.theme.model_space.grip_hot = color;
                    app.theme.model_space.grip_hot_rgb = None;
                    app.sync_model_space_theme(false);
                    Ok((format!("GRIPHOT = {color}"), true))
                }
                _ => Err("SETVAR: integer from 0 (Theme) to 255 required."
                    .into()),
            }
        }
        None => {
            Ok((format!("GRIPHOT = {}", app.theme.model_space.grip_hot), false))
        }
    }
}

/// GRIPHOVER.
fn setvar_griphover(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
    value: &Option<String>,
) -> Outcome {
    {
        match &value {
            Some(v) => match v.parse::<u8>() {
                Ok(color) => {
                    app.theme.model_space.grip_hover = color;
                    app.theme.model_space.grip_hover_rgb = None;
                    app.sync_model_space_theme(false);
                    Ok((format!("GRIPHOVER = {color}"), true))
                }
                _ => Err("SETVAR: integer from 0 (Theme) to 255 required."
                    .into()),
            },
            None => Ok((
                format!("GRIPHOVER = {}", app.theme.model_space.grip_hover),
                false,
            )),
        }
    }
}

/// SNAPANG.
fn setvar_snapang(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
    value: &Option<String>,
) -> Outcome {
    match &value {
        Some(v) => match v.parse::<f32>() {
            Ok(angle) if angle.is_finite() => {
                app.prefs.snap_angle_deg = angle.rem_euclid(360.0);
                Ok((format!("SNAPANG = {}", app.prefs.snap_angle_deg), true))
            }
            _ => Err("SETVAR: finite numeric value required.".into()),
        },
        None => Ok((format!("SNAPANG = {}", app.prefs.snap_angle_deg), false)),
    }
}

/// CLIPROMPTLINES.
fn setvar_clipromptlines(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
    value: &Option<String>,
) -> Outcome {
    match &value {
        Some(v) => match v.parse::<i32>() {
            Ok(n) if (0..=50).contains(&n) => {
                app.prefs.cliprompt_lines = n;
                app.command_line.set_cliprompt_lines(n as u8);
                Ok((format!("CLIPROMPTLINES = {n}"), true))
            }
            _ => Err("SETVAR: integer from 0 to 50 required.".into()),
        },
        None => Ok((
            format!("CLIPROMPTLINES = {}", app.prefs.cliprompt_lines),
            false,
        )),
    }
}

/// COMMANDLINEOPACITY.
fn setvar_commandlineopacity(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
    value: &Option<String>,
) -> Outcome {
    match &value {
        Some(v) => match v.parse::<u8>() {
            Ok(n) if (20..=100).contains(&n) => {
                app.command_line.set_opacity_percent(n);
                Ok((format!("COMMANDLINEOPACITY = {n}"), true))
            }
            _ => Err("SETVAR: integer from 20 to 100 required.".into()),
        },
        None => Ok((
            format!(
                "COMMANDLINEOPACITY = {}",
                app.command_line.opacity_percent()
            ),
            false,
        )),
    }
}

/// NAVVCUBEOPACITY.
fn setvar_navvcubeopacity(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
    value: &Option<String>,
) -> Outcome {
    match &value {
        Some(v) => match v.parse::<u8>() {
            Ok(n) if n <= 100 => {
                app.prefs.navvcube_opacity = n;
                for tab in &app.tabs {
                    tab.scene.view_state.viewcube_opacity.set(f32::from(n) / 100.0);
                }
                Ok((format!("NAVVCUBEOPACITY = {n}"), true))
            }
            _ => Err("SETVAR: integer from 0 to 100 required.".into()),
        },
        None => Ok((
            format!("NAVVCUBEOPACITY = {}", app.prefs.navvcube_opacity),
            false,
        )),
    }
}

/// NAVVCUBEORIENT: 1 turns the ViewCube with the UCS, 0 keeps it to the world.
fn setvar_navvcubeorient(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
    value: &Option<String>,
) -> Outcome {
    match value.as_deref() {
        Some(v @ ("0" | "1")) => {
            app.set_viewcube_follows_ucs(v == "1");
            Ok((format!("NAVVCUBEORIENT = {v}"), true))
        }
        Some(_) => Err("SETVAR: 0 or 1 required.".into()),
        None => Ok((
            format!("NAVVCUBEORIENT = {}", u8::from(app.prefs.viewcube_follows_ucs)),
            false,
        )),
    }
}

/// COMMANDLINEFADETIME.
fn setvar_commandlinefadetime(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
    value: &Option<String>,
) -> Outcome {
    match &value {
        Some(v) => match v.parse::<i32>() {
            Ok(n) if (0..=60000).contains(&n) => {
                app.prefs.commandline_fade_ms = n;
                app.command_line.set_commandline_fade_ms(n as u32);
                Ok((format!("COMMANDLINEFADETIME = {n}"), true))
            }
            _ => Err("SETVAR: integer from 0 to 60000 required.".into()),
        },
        None => Ok((
            format!("COMMANDLINEFADETIME = {}", app.prefs.commandline_fade_ms),
            false,
        )),
    }
}

pub(crate) fn parse_edge_color(value: &str) -> Option<Option<[u8; 3]>> {
    let value = value.trim().trim_start_matches("RGB:");
    if value.eq_ignore_ascii_case("BLACK") || value == "0" {
        return Some(None);
    }
    let parts: Vec<Option<u8>> = value.split(',').map(|p| p.trim().parse().ok()).collect();
    if let [Some(r), Some(g), Some(b)] = parts[..] {
        return Some(Some([r, g, b]));
    }
    crate::ui::window::attman_dialog::parse_color(value)
        .and_then(crate::ui::color_select::math::color_rgb)
        .map(|(r, g, b)| Some([r, g, b]))
}

/// Variables with a handler of their own: a function that answers SETVAR
/// for them and ends the command (`None` sends SETVAR on to its other
/// cases).
pub(crate) struct CommandVar {
    pub names: &'static [&'static str],
    pub run: fn(&mut OpenCADStudio, usize, &String, &Option<String>, &str) -> Option<Task<Message>>,
}

/// The variables with a handler of their own.
pub(crate) const COMMAND_VARS: &[CommandVar] = &[
    CommandVar {
        names: &["CANNOSCALE", "ANNOALLVISIBLE", "ANNOAUTOSCALE", "HPLAYER", "MSLTSCALE"],
        run: setvar_cannoscale,
    },
    CommandVar {
        names: &["GROUPDISPLAYMODE"],
        run: setvar_groupdisplaymode,
    },
    CommandVar {
        names: &["LOGFILEMODE", "LOGFILEON", "LOGFILEOFF"],
        run: setvar_logfilemode,
    },
    CommandVar {
        names: &["LOGFILEPATH"],
        run: setvar_logfilepath,
    },
    CommandVar {
        names: &["SAVEFILEPATH"],
        run: setvar_savefilepath,
    },
    CommandVar {
        names: &["MEASUREMODE"],
        run: setvar_measuremode,
    },
    CommandVar {
        names: &["OFFSETGAPTYPE"],
        run: setvar_offsetgaptype,
    },
    CommandVar {
        names: &["MATCHMODE"],
        run: setvar_matchmode,
    },
    CommandVar {
        names: &["XDWGFADECTL", "LAYLOCKFADECTL"],
        run: setvar_xdwgfadectl,
    },
    CommandVar {
        names: &["CETRANSPARENCY"],
        run: setvar_cetransparency,
    },
    CommandVar {
        names: &["CELWEIGHT"],
        run: setvar_celweight,
    },
    CommandVar {
        names: &["PDFIMPORTMODE", "PDFIMPORTFILTER", "PDFIMPORTLAYERS"],
        run: setvar_pdfimportmode,
    },
    CommandVar {
        names: &["PDFIMPORTIMAGEPATH"],
        run: setvar_pdfimportimagepath,
    },
    CommandVar {
        names: &["PDFSHXLAYER", "PDFSHXBESTFONT", "PDFSHXTEXTSETTINGS"],
        run: setvar_pdfshxlayer,
    },
    CommandVar {
        names: &["UCSORTHO", "UCSVIEW"],
        run: setvar_ucsortho,
    },
    CommandVar {
        names: &["DGNIMPORTMODE"],
        run: setvar_dgnimportmode,
    },
    CommandVar {
        names: &["SURFACEASSOCIATIVITY"],
        run: setvar_surfaceassociativity,
    },
    CommandVar {
        names: &["FIELDDISPLAY"],
        run: setvar_fielddisplay,
    },
    CommandVar {
        names: &["TRIMEXTENDMODE"],
        run: setvar_trimextendmode,
    },
    CommandVar {
        names: &["UCSDETECT"],
        run: setvar_ucsdetect,
    },
    CommandVar {
        names: &["SELECTSIMILARMODE"],
        run: setvar_selectsimilarmode,
    },
    CommandVar {
        names: &["OSNAPZ"],
        run: setvar_osnapz,
    },
    CommandVar {
        names: &["PROJMODE"],
        run: setvar_projmode,
    },
    CommandVar {
        names: &["SELECTIONCYCLING"],
        run: setvar_selectioncycling,
    },
    CommandVar {
        names: &["VPCONTROL"],
        run: setvar_vpcontrol,
    },
    CommandVar {
        names: &["SDI"],
        run: setvar_sdi,
    },
    CommandVar {
        names: &["FILEDIA"],
        run: setvar_filedia,
    },
    CommandVar {
        names: &["PDFOSNAP", "DWFOSNAP", "DGNOSNAP", "UOSNAP"],
        run: setvar_pdfosnap,
    },
    CommandVar {
        names: &["SHOWHIST", "SOLIDHIST"],
        run: setvar_showhist,
    },
    CommandVar {
        names: &["DIMCONTINUEMODE"],
        run: setvar_dimcontinuemode,
    },
    CommandVar {
        names: &[
            "CONSTRAINTSOLVEMODE",
            "CONSTRAINTINFER",
            "CONSTRAINTBARDISPLAY",
            "CONSTRAINTBARMODE",
            "CONSTRAINTNAMEFORMAT",
            "DYNCONSTRAINTDISPLAY",
            "CCONSTRAINTFORM",
        ],
        run: setvar_constraintsolvemode,
    },
    CommandVar {
        names: &["DONUTID", "DONUTOD"],
        run: setvar_donutid,
    },
    CommandVar {
        names: &crate::app::commands::default_vars::NAMES,
        run: setvar_command_default,
    },
    CommandVar {
        names: &["PLINEWID"],
        run: setvar_plinewid,
    },
    CommandVar {
        names: &[
            "FRAME",
            "IMAGEFRAME",
            "PDFFRAME",
            "DWFFRAME",
            "DGNFRAME",
            "WIPEOUTFRAME",
            "XCLIPFRAME",
            "POINTCLOUDCLIPFRAME",
        ],
        run: setvar_frame,
    },
    CommandVar {
        names: &crate::app::commands::center_vars::NAMES,
        run: setvar_center,
    },
    CommandVar {
        names: &[
            "USERI1",
            "USERI2",
            "USERI3",
            "USERI4",
            "USERI5",
            "USERR1",
            "USERR2",
            "USERR3",
            "USERR4",
            "USERR5",
            "USERS1",
            "USERS2",
            "USERS3",
            "USERS4",
            "USERS5",
        ],
        run: setvar_user_register,
    },
    CommandVar {
        names: &[
            "REVCLOUDAPPROXARCLEN",
            "REVCLOUDARCVARIANCE",
            "REVCLOUDCREATEMODE",
            "REVCLOUDGRIPS",
        ],
        run: setvar_revcloud,
    },
    CommandVar {
        names: &[
            "POINTCLOUD2DVSDISPLAY",
            "POINTCLOUDAUTOUPDATE",
            "POINTCLOUDBOUNDARY",
            "POINTCLOUDCACHESIZE",
            "POINTCLOUDDENSITY",
            "POINTCLOUDLIGHTING",
            "POINTCLOUDLIGHTSOURCE",
            "POINTCLOUDLOCK",
            "POINTCLOUDLOD",
            "POINTCLOUDPOINTMAX",
            "POINTCLOUDPOINTMAXLEGACY",
            "POINTCLOUDPOINTSIZE",
            "POINTCLOUDRTDENSITY",
            "POINTCLOUDSHADING",
            "POINTCLOUDVISRETAIN",
        ],
        run: setvar_point_cloud,
    },
    CommandVar {
        names: &[
            "LAYOUTCREATEVIEWPORT",
            "PICKLOCKED",
        ],
        run: setvar_layout_switches,
    },
    CommandVar {
        names: &["XREFOVERRIDE", "GEOMARKERVISIBILITY"],
        run: setvar_drawing_switch,
    },
    CommandVar {
        names: &[
            "TXT2MTXTCOMBINEMTEXT",
            "TXT2MTXTTEXTORDER",
            "TXT2MTXTWORDWRAP",
            "TXT2MTXTLINESPACING",
        ],
        run: setvar_txt2mtxt,
    },
    CommandVar {
        names: &[
            "PELLIPSE",
        ],
        run: setvar_pellipse,
    },
    CommandVar {
        names: crate::app::commands::plotvars::PLOT_SYSVARS,
        run: setvar_plot,
    },
    CommandVar {
        names: crate::app::commands::blockvars::BLOCK_SYSVARS,
        run: setvar_block,
    },
    CommandVar {
        names: crate::app::commands::block_editor_vars::NAMES,
        run: setvar_block_editor,
    },
    CommandVar {
        names: &["UCSFOLLOW"],
        run: setvar_ucsfollow,
    },
    CommandVar {
        names: &[
            "PERSPECTIVE",
            "GRIDMODE",
            "GRIDUNIT",
            "QPMODE",
            "QPLOCATION",
            "SNAPMODE",
            "SNAPUNIT",
            "SNAPTYPE",
            "SNAPISOPAIR",
            "POLARANG",
            "POLARMODE",
            "FACETRES",
        ],
        run: setvar_view_grid,
    },
    CommandVar {
        names: &["LWDISPLAY", "SAVETIME", "UCSICON"],
        run: setvar_of_command,
    },
    CommandVar {
        names: &["COLORSCHEME"],
        run: setvar_colorscheme,
    },
];

/// A value typed for SETVAR, read once for the handlers that read a plain
/// number: arithmetic works (`=2*4`). HPGAPTOL, DONUTID, DONUTOD, PLINEWID,
/// CENTEREXE, SKETCHINC and COMPARETOLERANCE are lengths: unit names work.
/// So are the radii and distances FILLET, CHAMFER, OFFSET and CIRCLE start with.
/// ANGBASE, SNAPANG, CHAMFERD and POLARANG are in degrees, so a plain number stays degrees and an
/// angle unit name converts (`100g`). The header table reads its own values with their kinds, and
/// text that is not a number (a name, a path) passes through unchanged.
pub(crate) fn typed_value(name: &str, value: &str) -> String {
    use crate::entities::entry::{parse_entry, EntryKind};
    // A comma or semicolon separates the parts of a point (GRIDUNIT 10,10):
    // read as a decimal comma, `1,2` would become one number.
    if crate::entities::header_vars::find(name).is_some() || value.contains([',', ';']) {
        return value.to_string();
    }
    let number = parse_entry(value, EntryKind::Scalar).ok();
    let number = match name {
        "ANGBASE" | "SNAPANG" | "CHAMFERD" | "POLARANG" => number
            .or_else(|| crate::entities::common::parse_typed_angle(value).map(f64::to_degrees)),
        // Lengths kept outside the header table, in drawing units.
        "HPGAPTOL" | "DONUTID" | "DONUTOD" | "PLINEWID" | "CENTEREXE" | "SKETCHINC"
        | "COMPARETOLERANCE" | "FILLETRAD" | "CHAMFERA" | "CHAMFERB" | "CHAMFERC"
        | "OFFSETDIST" | "CIRCLERAD" => crate::entities::common::parse_typed_length(value),
        _ => number,
    };
    number.map_or_else(|| value.to_string(), |n| n.to_string())
}

/// The variable with a handler of its own called `name`, if it is one.
pub(crate) fn command_var(name: &str) -> Option<&'static CommandVar> {
    // `REVCLOUDAPPROXARCLEN@x,y,z`: a variable given as two points carries
    // the first one after `@` while it waits for the second.
    let name = name.split('@').next().unwrap_or(name);
    COMMAND_VARS.iter().find(|var| var.names.contains(&name))
}

/// Annotation and hatch variables live with the drawing's
/// annotation state rather than the generic scalar table:
/// route them here so SETVAR can read and write them like
/// the variables that have their own commands (#M025).
fn setvar_cannoscale(
    app: &mut OpenCADStudio,
    i: usize,
    name: &String,
    value: &Option<String>,
    _cmd: &str,
) -> Option<Task<Message>> {
    Some(app.annotation_setvar(i, name, value.as_deref()))
}

/// GROUPDISPLAYMODE.
fn setvar_groupdisplaymode(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
    value: &Option<String>,
    cmd: &str,
) -> Option<Task<Message>> {
    app.group_display_setvar(value.as_deref());
    Some(app.finish_dispatch(cmd))
}

/// LOGFILEMODE / LOGFILEON / LOGFILEOFF.
fn setvar_logfilemode(
    app: &mut OpenCADStudio,
    _i: usize,
    name: &String,
    value: &Option<String>,
    cmd: &str,
) -> Option<Task<Message>> {
    app.log_file_setvar(name, value.as_deref());
    Some(app.finish_dispatch(cmd))
}

/// LOGFILEPATH.
fn setvar_logfilepath(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
    value: &Option<String>,
    cmd: &str,
) -> Option<Task<Message>> {
    app.log_file_path_setvar(value.as_deref());
    Some(app.finish_dispatch(cmd))
}

/// SAVEFILEPATH.
fn setvar_savefilepath(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
    value: &Option<String>,
    cmd: &str,
) -> Option<Task<Message>> {
    app.save_file_path_setvar(value.as_deref());
    Some(app.finish_dispatch(cmd))
}

/// MEASUREMODE.
fn setvar_measuremode(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
    value: &Option<String>,
    cmd: &str,
) -> Option<Task<Message>> {
    app.measure_mode_setvar(value.as_deref());
    Some(app.finish_dispatch(cmd))
}

/// OFFSETGAPTYPE.
fn setvar_offsetgaptype(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
    value: &Option<String>,
    cmd: &str,
) -> Option<Task<Message>> {
    app.offset_gap_setvar(value.as_deref());
    Some(app.finish_dispatch(cmd))
}

/// MATCHMODE.
fn setvar_matchmode(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
    value: &Option<String>,
    cmd: &str,
) -> Option<Task<Message>> {
    app.match_mode_setvar(value.as_deref());
    Some(app.finish_dispatch(cmd))
}

/// XDWGFADECTL / LAYLOCKFADECTL.
fn setvar_xdwgfadectl(
    app: &mut OpenCADStudio,
    _i: usize,
    name: &String,
    value: &Option<String>,
    cmd: &str,
) -> Option<Task<Message>> {
    let locked = name == "LAYLOCKFADECTL";
    let current = if locked {
        app.display_options.layer_lock
    } else {
        app.display_options.xref
    };
    if let Some(value) = &value {
        match value.parse::<i32>().ok().filter(|v| (-90..=90).contains(v)) {
            Some(fade) if locked => app.set_layer_lock_fade(fade),
            Some(fade) => app.set_xref_fade(fade),
            // Refused: say why and ask again.
            None => {
                app.command_line
                    .push_rejection("Requires an integer between -90 and 90.");
                app.command_line.push_output(
                    &crate::ui::command_line::value_prompt(name, &current),
                );
                app.pending.pending_setvar = Some(name.clone());
            }
        }
    } else {
        app.command_line.push_output(
            &crate::ui::command_line::value_prompt(name, &current),
        );
        app.pending.pending_setvar = Some(name.clone());
    }
    Some(app.finish_dispatch(cmd))
}

/// A CELWEIGHT value: -1 ByLayer, -2 ByBlock, -3 Default, or one of the
/// standard lineweights in hundredths of a millimetre.
fn parse_celweight(value: &str) -> Option<i16> {
    let v = value.trim().parse::<i16>().ok()?;
    match v {
        -3..=-1 => Some(v),
        0.. => crate::ui::window::attman_dialog::parse_lineweight(&format!("{}", f64::from(v) / 100.0))
            .filter(|weight| weight.value() == v)
            .map(|_| v),
        _ => None,
    }
}

/// CELWEIGHT: the lineweight new objects get.
fn setvar_celweight(
    app: &mut OpenCADStudio,
    i: usize,
    name: &String,
    value: &Option<String>,
    cmd: &str,
) -> Option<Task<Message>> {
    let current = app.tabs[i].scene.session.document.header.current_line_weight;
    if let Some(value) = &value {
        match parse_celweight(value) {
            Some(weight) => {
                if current != weight {
                    app.push_undo_snapshot(i, name);
                    app.tabs[i].scene.session.document.header.current_line_weight = weight;
                    app.tabs[i].dirty = true;
                    app.refresh_properties();
                }
                app.command_line.push_output(&format!("CELWEIGHT = {weight}"));
            }
            None => app.command_line.push_rejection(
                "CELWEIGHT: expected ByLayer (-1), ByBlock (-2), Default (-3) or a standard lineweight in hundredths of a millimetre.",
            ),
        }
    } else {
        app.command_line
            .push_output(&crate::ui::command_line::value_prompt("CELWEIGHT", &current.to_string()));
        app.pending.pending_setvar = Some(name.clone());
    }
    Some(app.finish_dispatch(cmd))
}

/// CETRANSPARENCY.
fn setvar_cetransparency(
    app: &mut OpenCADStudio,
    i: usize,
    name: &String,
    value: &Option<String>,
    cmd: &str,
) -> Option<Task<Message>> {
    let current = app.tabs[i].scene.session.document.current_entity_transparency();
    if let Some(value) = &value {
        match crate::scene::creation_style::parse_current_transparency(value) {
            Some(transparency) => {
                if current != transparency {
                    app.push_undo_snapshot(i, name);
                    if !app.tabs[i].scene.session.document.set_current_entity_transparency(transparency) {
                        app.discard_last_undo_entry(i);
                        app.command_line.push_error("CETRANSPARENCY: drawing variable dictionary is invalid.");
                        return Some(app.finish_dispatch(cmd));
                    }
                    app.tabs[i].dirty = true;
                    app.refresh_properties();
                }
                app.command_line.push_output(&format!("CETRANSPARENCY = {}", crate::scene::creation_style::current_transparency_label(transparency)));
            }
            None => app.command_line.push_rejection("CETRANSPARENCY: expected ByLayer (-1), ByBlock (-2), or an integer from 0 to 90."),
        }
    } else {
        app.command_line
            .push_output(&crate::ui::command_line::value_prompt(
                "CETRANSPARENCY",
                &crate::scene::creation_style::current_transparency_label(
                    current,
                ),
            ));
        app.pending.pending_setvar = Some(name.clone());
    }
    Some(app.finish_dispatch(cmd))
}

/// Snapping to the geometry inside underlays (one switch for
/// PDF underlays and underlays in general).
/// The PDF Import Settings' options as bits.
fn setvar_pdfimportmode(
    app: &mut OpenCADStudio,
    _i: usize,
    name: &String,
    value: &Option<String>,
    cmd: &str,
) -> Option<Task<Message>> {
    use crate::modules::insert::pdf_import::{
        import_settings, set_import_settings, ImportLayers,
    };
    let mut settings = import_settings();
    let (current, max) = match name.as_str() {
        "PDFIMPORTMODE" => (settings.mode(), 31),
        "PDFIMPORTFILTER" => (settings.filter(), 15),
        _ => (settings.layers_value(), 2),
    };
    if let Some(value) = &value {
        match value.parse::<i16>().ok().filter(|v| (0..=max).contains(v)) {
            Some(v) => {
                match name.as_str() {
                    "PDFIMPORTMODE" => settings.set_mode(v),
                    "PDFIMPORTFILTER" => settings.set_filter(v),
                    _ => {
                        settings.layers = [
                            ImportLayers::Pdf,
                            ImportLayers::Object,
                            ImportLayers::Current,
                        ][v as usize]
                    }
                }
                set_import_settings(settings);
            }
            None => app.command_line.push_rejection(&format!(
                "Requires an integer between 0 and {max}."
            )),
        }
    } else {
        app.command_line
            .push_output(&crate::ui::command_line::value_prompt(
                name, &current,
            ));
        app.pending.pending_setvar = Some(name.clone());
    }
    Some(app.finish_dispatch(cmd))
}

/// A folder name; "." clears it.
fn setvar_pdfimportimagepath(
    app: &mut OpenCADStudio,
    _i: usize,
    name: &String,
    value: &Option<String>,
    cmd: &str,
) -> Option<Task<Message>> {
    use crate::modules::insert::pdf_import::{image_path, set_image_path};
    match &value {
        Some(value) => {
            let value = value.trim().trim_matches('"');
            set_image_path(if value == "." {
                String::new()
            } else {
                value.to_string()
            });
        }
        None => {
            app.command_line.push_output(
                &crate::ui::command_line::value_prompt_or_none(
                    "PDFIMPORTIMAGEPATH",
                    &image_path(),
                ),
            );
            app.pending.pending_setvar = Some(name.clone());
        }
    }
    Some(app.finish_dispatch(cmd))
}

/// PDFSHXTEXT's profile switches, taken as 1 / 0 or ON / OFF;
/// PDFSHXTEXTSETTINGS shows its value as a number.
fn setvar_pdfshxlayer(
    app: &mut OpenCADStudio,
    _i: usize,
    name: &String,
    value: &Option<String>,
    cmd: &str,
) -> Option<Task<Message>> {
    use crate::modules::insert::pdf_shx_text::{set_settings, settings};
    let mut s = settings();
    let on = match name.as_str() {
        "PDFSHXLAYER" => s.current_layer,
        "PDFSHXBESTFONT" => s.best_font,
        _ => s.show_settings,
    };
    let current = if name == "PDFSHXTEXTSETTINGS" {
        i16::from(on).to_string()
    } else if on {
        "ON".to_string()
    } else {
        "OFF".to_string()
    };
    let parsed = value.as_deref().map(|v| {
        match v
            .trim()
            .trim_start_matches('_')
            .to_ascii_uppercase()
            .as_str()
        {
            "1" | "ON" => Some(true),
            "0" | "OFF" => Some(false),
            _ => None,
        }
    });
    match parsed {
        Some(Some(v)) => {
            if v != on {
                match name.as_str() {
                    "PDFSHXLAYER" => s.current_layer = v,
                    "PDFSHXBESTFONT" => s.best_font = v,
                    _ => s.show_settings = v,
                }
                set_settings(s);
                app.prefs.pdf_shx_text = crate::modules::insert::pdf_shx_text::settings();
                app.save_config();
            }
        }
        Some(None) => {
            app.command_line.push_rejection(
                crate::t!("Requires 0 or 1 only, or option keyword.").as_ref(),
            );
            app.command_line.push_output(
                &crate::ui::command_line::value_prompt(name, &current),
            );
            app.pending.pending_setvar = Some(name.clone());
        }
        None => {
            app.command_line.push_output(
                &crate::ui::command_line::value_prompt(name, &current),
            );
            app.pending.pending_setvar = Some(name.clone());
        }
    }
    Some(app.finish_dispatch(cmd))
}

/// UCSORTHO / UCSVIEW.
fn setvar_ucsortho(
    app: &mut OpenCADStudio,
    _i: usize,
    name: &String,
    value: &Option<String>,
    cmd: &str,
) -> Option<Task<Message>> {
    use crate::modules::view::view_cmd;
    let current = i16::from(if name == "UCSORTHO" {
        app.prefs.ucs_ortho
    } else {
        view_cmd::ucs_view()
    });
    match value
        .as_deref()
        .map(|v| v.trim().parse::<i16>().ok().filter(|v| (0..=1).contains(v)))
    {
        Some(Some(mode)) => {
            if current != mode {
                if name == "UCSORTHO" {
                    app.prefs.ucs_ortho = mode == 1;
                } else {
                    app.prefs.ucs_view = mode == 1;
                    view_cmd::set_ucs_view(mode == 1);
                }
                app.save_config();
            }
        }
        Some(None) => {
            app.command_line
                .push_rejection(crate::t!("Requires 0 or 1 only.").as_ref());
            app.command_line.push_output(
                &crate::ui::command_line::value_prompt(name, &current),
            );
            app.pending.pending_setvar = Some(name.clone());
        }
        None => {
            app.command_line.push_output(
                &crate::ui::command_line::value_prompt(name, &current),
            );
            app.pending.pending_setvar = Some(name.clone());
        }
    }
    Some(app.finish_dispatch(cmd))
}

/// DGNIMPORTMODE.
fn setvar_dgnimportmode(
    app: &mut OpenCADStudio,
    _i: usize,
    name: &String,
    value: &Option<String>,
    cmd: &str,
) -> Option<Task<Message>> {
    // Where DGNIMPORT puts the model: 0 a new drawing, 1 the
    // current one keeping its definitions, 2 the current one
    // with prefixed names.
    use crate::modules::insert::dgn_import::{set_settings, settings};
    let mut s = settings();
    let current = s.mode;
    match value
        .as_deref()
        .map(|v| v.trim().parse::<u8>().ok().filter(|v| *v <= 2))
    {
        Some(Some(mode)) => {
            if current != mode {
                s.mode = mode;
                set_settings(s);
                app.prefs.dgn_import = crate::modules::insert::dgn_import::settings();
                app.save_config();
            }
        }
        Some(None) => {
            app.command_line
                .push_rejection("Requires an integer between 0 and 2.");
            app.command_line.push_output(
                &crate::ui::command_line::value_prompt(
                    "DGNIMPORTMODE",
                    &current,
                ),
            );
            app.pending.pending_setvar = Some(name.clone());
        }
        None => {
            app.command_line.push_output(
                &crate::ui::command_line::value_prompt(
                    "DGNIMPORTMODE",
                    &current,
                ),
            );
            app.pending.pending_setvar = Some(name.clone());
        }
    }
    Some(app.finish_dispatch(cmd))
}

/// SURFACEASSOCIATIVITY.
fn setvar_surfaceassociativity(
    app: &mut OpenCADStudio,
    _i: usize,
    name: &String,
    value: &Option<String>,
    cmd: &str,
) -> Option<Task<Message>> {
    
    let current = i16::from(app.prefs.surface_associativity);
    match value
        .as_deref()
        .map(|v| v.trim().parse::<i16>().ok().filter(|v| (0..=1).contains(v)))
    {
        Some(Some(mode)) => {
            if current != mode {
                app.set_surface_associativity(mode == 1);
                app.save_config();
            }
        }
        Some(None) => {
            app.command_line
                .push_rejection(crate::t!("Requires 0 or 1 only.").as_ref());
            app.command_line.push_output(
                &crate::ui::command_line::value_prompt(
                    "SURFACEASSOCIATIVITY",
                    &current,
                ),
            );
            app.pending.pending_setvar = Some(name.clone());
        }
        None => {
            app.command_line.push_output(
                &crate::ui::command_line::value_prompt(
                    "SURFACEASSOCIATIVITY",
                    &current,
                ),
            );
            app.pending.pending_setvar = Some(name.clone());
        }
    }
    Some(app.finish_dispatch(cmd))
}

/// FIELDDISPLAY.
fn setvar_fielddisplay(
    app: &mut OpenCADStudio,
    _i: usize,
    name: &String,
    value: &Option<String>,
    cmd: &str,
) -> Option<Task<Message>> {
    let current = i16::from(app.display_options.field_display);
    match value
        .as_deref()
        .map(|v| v.trim().parse::<i16>().ok().filter(|v| (0..=1).contains(v)))
    {
        Some(Some(mode)) => {
            if current != mode {
                app.prefs.field_display = mode == 1;
                app.sync_display_options();
                // A profile setting: redraw the fields of every open drawing.
                for tab in &mut app.tabs {
                    let changes: Vec<_> = tab
                        .scene
                        .session.document
                        .entities()
                        .filter(|e| {
                            crate::entities::field::hosts_field(
                                &tab.scene.session.document,
                                e,
                            )
                        })
                        .map(|e| {
                            (
                                e.common().handle,
                                crate::scene::ChangeKind::Modified,
                            )
                        })
                        .collect();
                    if !changes.is_empty() {
                        tab.scene.bump_entities(&changes);
                    }
                }
                app.save_config();
            }
        }
        Some(None) => {
            app.command_line
                .push_rejection(crate::t!("Requires 0 or 1 only.").as_ref());
            app.command_line.push_output(
                &crate::ui::command_line::value_prompt(
                    "FIELDDISPLAY",
                    &current,
                ),
            );
            app.pending.pending_setvar = Some(name.clone());
        }
        None => {
            app.command_line.push_output(
                &crate::ui::command_line::value_prompt(
                    "FIELDDISPLAY",
                    &current,
                ),
            );
            app.pending.pending_setvar = Some(name.clone());
        }
    }
    Some(app.finish_dispatch(cmd))
}

/// TRIMEXTENDMODE.
fn setvar_trimextendmode(
    app: &mut OpenCADStudio,
    _i: usize,
    name: &String,
    value: &Option<String>,
    cmd: &str,
) -> Option<Task<Message>> {
    use crate::modules::draw::modify::trim;
    let current = i16::from(trim::quick_mode());
    let prompt =
        crate::ui::command_line::value_prompt("TRIMEXTENDMODE", &current);
    match value
        .as_deref()
        .map(|v| v.trim().parse::<i16>().ok().filter(|v| (0..=1).contains(v)))
    {
        Some(Some(mode)) => {
            if current != mode {
                trim::set_quick_mode(mode == 1);
                app.prefs.trim_extend_quick = mode == 1;
                app.save_config();
            }
        }
        Some(None) => {
            app.command_line
                .push_rejection(crate::t!("Requires 0 or 1 only.").as_ref());
            app.command_line.push_output(&prompt);
            app.pending.pending_setvar = Some(name.clone());
        }
        None => {
            app.command_line.push_output(&prompt);
            app.pending.pending_setvar = Some(name.clone());
        }
    }
    Some(app.finish_dispatch(cmd))
}

/// UCSDETECT.
fn setvar_ucsdetect(
    app: &mut OpenCADStudio,
    _i: usize,
    name: &String,
    value: &Option<String>,
    cmd: &str,
) -> Option<Task<Message>> {
    let current = i16::from(app.prefs.dynamic_ucs);
    let prompt = crate::ui::command_line::value_prompt("UCSDETECT", &current);
    match value
        .as_deref()
        .map(|v| v.trim().parse::<i16>().ok().filter(|v| (0..=1).contains(v)))
    {
        Some(Some(mode)) => {
            app.prefs.dynamic_ucs = mode == 1;
            app.persist_settings_if_changed();
        }
        Some(None) => {
            app.command_line
                .push_rejection(crate::t!("Requires 0 or 1 only.").as_ref());
            app.command_line.push_output(&prompt);
            app.pending.pending_setvar = Some(name.clone());
        }
        None => {
            app.command_line.push_output(&prompt);
            app.pending.pending_setvar = Some(name.clone());
        }
    }
    Some(app.finish_dispatch(cmd))
}

/// SELECTSIMILARMODE.
fn setvar_selectsimilarmode(
    app: &mut OpenCADStudio,
    _i: usize,
    name: &String,
    value: &Option<String>,
    cmd: &str,
) -> Option<Task<Message>> {
    let current = app.prefs.select_similar_mode;
    let prompt =
        crate::ui::command_line::value_prompt("SELECTSIMILARMODE", &current);
    match value
        .as_deref()
        .map(|v| v.trim().parse::<u16>().ok().filter(|v| *v <= 255))
    {
        Some(Some(mode)) => {
            if app.prefs.select_similar_mode != mode {
                app.prefs.select_similar_mode = mode;
                app.persist_settings_if_changed();
            }
        }
        Some(None) => {
            let (min, max) = (0, 255);
            app.command_line.push_rejection(&crate::tf!(
                "Requires an integer between {min} and {max}."
            ));
            app.command_line.push_output(&prompt);
            app.pending.pending_setvar = Some(name.clone());
        }
        None => {
            app.command_line.push_output(&prompt);
            app.pending.pending_setvar = Some(name.clone());
        }
    }
    Some(app.finish_dispatch(cmd))
}

/// OSNAPZ.
fn setvar_osnapz(
    app: &mut OpenCADStudio,
    _i: usize,
    name: &String,
    value: &Option<String>,
    cmd: &str,
) -> Option<Task<Message>> {
    let current = app.osnapz();
    let prompt = crate::ui::command_line::value_prompt("OSNAPZ", &current);
    match value
        .as_deref()
        .map(|v| v.trim().parse::<i16>().ok().filter(|v| (0..=2).contains(v)))
    {
        Some(Some(mode)) => app.set_osnapz(mode),
        Some(None) => {
            let (min, max) = (0, 2);
            app.command_line.push_rejection(&crate::tf!(
                "Requires an integer between {min} and {max}."
            ));
            app.command_line.push_output(&prompt);
            app.pending.pending_setvar = Some(name.clone());
        }
        None => {
            app.command_line.push_output(&prompt);
            app.pending.pending_setvar = Some(name.clone());
        }
    }
    Some(app.finish_dispatch(cmd))
}

/// PROJMODE: 0 and 1 the current UCS, 2 the view (TRIM, EXTEND).
fn setvar_projmode(
    app: &mut OpenCADStudio,
    _i: usize,
    name: &String,
    value: &Option<String>,
    cmd: &str,
) -> Option<Task<Message>> {
    let current = app.prefs.proj_mode;
    let prompt = crate::ui::command_line::value_prompt("PROJMODE", &current);
    match value
        .as_deref()
        .map(|v| v.trim().parse::<i16>().ok().filter(|v| (0..=2).contains(v)))
    {
        Some(Some(mode)) => {
            if app.prefs.proj_mode != mode {
                app.prefs.proj_mode = mode;
                app.persist_settings_if_changed();
            }
        }
        Some(None) => {
            let (min, max) = (0, 2);
            app.command_line.push_rejection(&crate::tf!(
                "Requires an integer between {min} and {max}."
            ));
            app.command_line.push_output(&prompt);
            app.pending.pending_setvar = Some(name.clone());
        }
        None => {
            app.command_line.push_output(&prompt);
            app.pending.pending_setvar = Some(name.clone());
        }
    }
    Some(app.finish_dispatch(cmd))
}

/// SELECTIONCYCLING.
fn setvar_selectioncycling(
    app: &mut OpenCADStudio,
    _i: usize,
    name: &String,
    value: &Option<String>,
    cmd: &str,
) -> Option<Task<Message>> {
    let current = app.selection_ui.selection_cycling;
    let prompt =
        crate::ui::command_line::value_prompt("SELECTIONCYCLING", &current);
    match value
        .as_deref()
        .map(|v| v.trim().parse::<i16>().ok().filter(|v| (-2..=2).contains(v)))
    {
        Some(Some(mode)) => {
            if app.selection_ui.selection_cycling != mode {
                app.set_selection_cycling(mode);
                app.persist_settings_if_changed();
            }
        }
        Some(None) => {
            let (min, max) = (-2, 2);
            app.command_line.push_rejection(&crate::tf!(
                "Requires an integer between {min} and {max}."
            ));
            app.command_line.push_output(&prompt);
            app.pending.pending_setvar = Some(name.clone());
        }
        None => {
            app.command_line.push_output(&prompt);
            app.pending.pending_setvar = Some(name.clone());
        }
    }
    Some(app.finish_dispatch(cmd))
}

/// VPCONTROL.
fn setvar_vpcontrol(
    app: &mut OpenCADStudio,
    _i: usize,
    name: &String,
    value: &Option<String>,
    cmd: &str,
) -> Option<Task<Message>> {
    let current = i16::from(app.prefs.show_viewport_controls);
    let prompt = crate::ui::command_line::value_prompt("VPCONTROL", &current);
    match value
        .as_deref()
        .map(|v| v.trim().parse::<i16>().ok().filter(|v| (0..=1).contains(v)))
    {
        Some(Some(mode)) => {
            app.prefs.show_viewport_controls = mode == 1;
            app.persist_settings_if_changed();
        }
        Some(None) => {
            app.command_line
                .push_rejection(crate::t!("Requires 0 or 1 only.").as_ref());
            app.command_line.push_output(&prompt);
            app.pending.pending_setvar = Some(name.clone());
        }
        None => {
            app.command_line.push_output(&prompt);
            app.pending.pending_setvar = Some(name.clone());
        }
    }
    Some(app.finish_dispatch(cmd))
}

/// SDI 1: one drawing at a time (OPEN closes the current one).
fn setvar_sdi(
    app: &mut OpenCADStudio,
    _i: usize,
    name: &String,
    value: &Option<String>,
    cmd: &str,
) -> Option<Task<Message>> {
    let current = i16::from(app.sdi);
    let prompt = crate::ui::command_line::value_prompt("SDI", &current);
    match value
        .as_deref()
        .map(|v| v.trim().parse::<i16>().ok().filter(|v| (0..=1).contains(v)))
    {
        Some(Some(mode)) => app.sdi = mode == 1,
        Some(None) => {
            app.command_line
                .push_rejection(crate::t!("Requires 0 or 1 only.").as_ref());
            app.command_line.push_output(&prompt);
            app.pending.pending_setvar = Some(name.clone());
        }
        None => {
            app.command_line.push_output(&prompt);
            app.pending.pending_setvar = Some(name.clone());
        }
    }
    Some(app.finish_dispatch(cmd))
}

/// FILEDIA.
fn setvar_filedia(
    app: &mut OpenCADStudio,
    _i: usize,
    name: &String,
    value: &Option<String>,
    cmd: &str,
) -> Option<Task<Message>> {
    let current = i16::from(crate::sys::file_dia());
    match value
        .as_deref()
        .map(|v| v.trim().parse::<i16>().ok().filter(|v| (0..=1).contains(v)))
    {
        Some(Some(mode)) => {
            if current != mode {
                app.prefs.file_dia = mode == 1;
                crate::sys::set_file_dia(mode == 1);
                app.save_config();
            }
        }
        Some(None) => {
            app.command_line
                .push_rejection(crate::t!("Requires 0 or 1 only.").as_ref());
            app.command_line.push_output(
                &crate::ui::command_line::value_prompt("FILEDIA", &current),
            );
            app.pending.pending_setvar = Some(name.clone());
        }
        None => {
            app.command_line.push_output(
                &crate::ui::command_line::value_prompt("FILEDIA", &current),
            );
            app.pending.pending_setvar = Some(name.clone());
        }
    }
    Some(app.finish_dispatch(cmd))
}

/// PDFOSNAP / DWFOSNAP / DGNOSNAP / UOSNAP.
fn setvar_pdfosnap(
    app: &mut OpenCADStudio,
    i: usize,
    name: &String,
    value: &Option<String>,
    cmd: &str,
) -> Option<Task<Message>> {
    use crate::scene::model::pdf_vector as pv;
    use document::entities::UnderlayType;
    // UOSNAP sets every kind and reads 2 while they differ.
    let kind = match name.as_str() {
        "PDFOSNAP" => Some(UnderlayType::Pdf),
        "DWFOSNAP" => Some(UnderlayType::Dwf),
        "DGNOSNAP" => Some(UnderlayType::Dgn),
        _ => None,
    };
    let current = kind
        .map_or_else(pv::uosnap, |kind| i16::from(pv::underlay_osnap(kind)));
    if let Some(value) = &value {
        match value
            .parse::<i16>()
            .ok()
            .filter(|value| (0..=1).contains(value))
        {
            Some(mode) => {
                if current != mode {
                    match kind {
                        Some(kind) => pv::set_underlay_osnap(kind, mode == 1),
                        None => pv::set_uosnap(mode == 1),
                    }
                    app.tabs[i].scene.reseed_underlays();
                    app.sync_underlay_tab();
                }
            }
            None => app.command_line.push_rejection("Requires 0 or 1 only"),
        }
    } else {
        app.command_line
            .push_output(&crate::ui::command_line::value_prompt(
                name, &current,
            ));
        app.pending.pending_setvar = Some(name.clone());
    }
    Some(app.finish_dispatch(cmd))
}

/// SHOWHIST / SOLIDHIST.
fn setvar_showhist(
    app: &mut OpenCADStudio,
    i: usize,
    name: &String,
    value: &Option<String>,
    cmd: &str,
) -> Option<Task<Message>> {
    let current = if name == "SHOWHIST" {
        app.tabs[i]
            .scene
            .session.document
            .header
            .show_solid_history
            .clamp(0, 2)
    } else {
        i16::from(app.tabs[i].scene.session.document.header.record_solid_history)
    };
    if let Some(value) = &value {
        let maximum = if name == "SHOWHIST" { 2 } else { 1 };
        match value
            .parse::<i16>()
            .ok()
            .filter(|value| (0..=maximum).contains(value))
        {
            Some(mode) => {
                if current != mode {
                    app.push_undo_snapshot(i, name);
                    if name == "SHOWHIST" {
                        app.tabs[i].scene.session.document.header.show_solid_history =
                            mode;
                        app.tabs[i].scene.bump_geometry();
                    } else {
                        app.tabs[i]
                            .scene
                            .session.document
                            .header
                            .record_solid_history = mode != 0;
                    }
                    app.tabs[i].dirty = true;
                    app.refresh_properties();
                }
                app.command_line
                    .push_output(&crate::tf!("{name} = {mode}"));
            }
            None => app.command_line.push_rejection(&crate::tf!(
                "{name}: expected an integer from 0 to {maximum}."
            )),
        }
    } else {
        app.command_line.push_output(&crate::tf!(
            "Enter new value for {name} <{current}>:"
        ));
        app.pending.pending_setvar = Some(name.clone());
    }
    Some(app.finish_dispatch(cmd))
}

/// DIMCONTINUEMODE.
fn setvar_dimcontinuemode(
    app: &mut OpenCADStudio,
    _i: usize,
    name: &String,
    value: &Option<String>,
    cmd: &str,
) -> Option<Task<Message>> {
    let current = app.prefs.dimension_continue_mode;
    if let Some(value) = &value {
        match value.parse::<i16>() {
            Ok(mode @ 0..=1) => {
                app.prefs.dimension_continue_mode = mode;
                app.persist_settings_if_changed();
                app.command_line
                    .push_output(&crate::tf!("DIMCONTINUEMODE = {mode}"));
            }
            _ => app.command_line.push_rejection(
                crate::t!("SETVAR: DIMCONTINUEMODE requires 0 or 1.").as_ref(),
            ),
        }
    } else {
        app.command_line.push_output(
            crate::tf!("Enter new value for {name} <{current}>:").as_ref(),
        );
        app.pending.pending_setvar = Some(name.clone());
    }
    Some(app.finish_dispatch(cmd))
}

/// The parametric constraint variables (CONSTRAINTSOLVEMODE, CONSTRAINTINFER,
/// the constraint bar and name format, DYNCONSTRAINTDISPLAY, CCONSTRAINTFORM).
fn setvar_constraintsolvemode(
    app: &mut OpenCADStudio,
    i: usize,
    name: &String,
    value: &Option<String>,
    cmd: &str,
) -> Option<Task<Message>> {
    let current = match name.as_str() {
        "CONSTRAINTSOLVEMODE" => i16::from(app.prefs.constraint_solve_mode),
        "CONSTRAINTINFER" => i16::from(app.prefs.constraint_infer),
        "CONSTRAINTBARDISPLAY" => app.prefs.constraint_bar_display,
        "CONSTRAINTBARMODE" => app.prefs.constraint_bar_mode,
        "CONSTRAINTNAMEFORMAT" => {
            i16::from(app.tabs[i].scene.parametrics.constraint_name_format)
        }
        "DYNCONSTRAINTDISPLAY" => {
            i16::from(app.tabs[i].scene.parametrics.dynamic_constraint_display)
        }
        "CCONSTRAINTFORM" => i16::from(app.constraint_ui.constraint_form_annotational),
        _ => unreachable!(),
    };
    let maximum = match name.as_str() {
        "CONSTRAINTBARDISPLAY" => 3,
        "CONSTRAINTBARMODE" => 4095,
        "CONSTRAINTNAMEFORMAT" => 2,
        _ => 1,
    };
    if let Some(value) = &value {
        match value
            .parse::<i16>()
            .ok()
            .filter(|value| (0..=maximum).contains(value))
        {
            Some(mode) => {
                match name.as_str() {
                    "CONSTRAINTSOLVEMODE" => {
                        app.prefs.constraint_solve_mode = mode != 0
                    }
                    "CONSTRAINTINFER" => app.prefs.constraint_infer = mode != 0,
                    "CONSTRAINTBARDISPLAY" => {
                        app.prefs.constraint_bar_display = mode
                    }
                    "CONSTRAINTBARMODE" => app.prefs.constraint_bar_mode = mode,
                    "CONSTRAINTNAMEFORMAT" => {
                        app.tabs[i].scene.parametrics.constraint_name_format = mode as u8;
                        app.tabs[i].scene.refresh_dynamic_dimension_texts();
                        app.tabs[i].dirty = true;
                    }
                    "DYNCONSTRAINTDISPLAY" => {
                        app.tabs[i].scene.parametrics.dynamic_constraint_display =
                            mode != 0;
                        app.tabs[i].scene.refresh_hidden_dynamic_dimensions();
                    }
                    // The form new dimensional constraints take
                    // (0 dynamic, 1 annotational), as DCFORM sets.
                    "CCONSTRAINTFORM" => {
                        app.constraint_ui.constraint_form_annotational = mode != 0
                    }
                    _ => unreachable!(),
                }
                app.persist_settings_if_changed();
                app.command_line
                    .push_output(&crate::tf!("{name} = {mode}"));
            }
            None => app.command_line.push_rejection(&crate::tf!(
                "{name}: expected an integer from 0 to {maximum}."
            )),
        }
    } else {
        app.command_line.push_output(
            crate::tf!("Enter new value for {name} <{current}>:").as_ref(),
        );
        app.pending.pending_setvar = Some(name.clone());
    }
    Some(app.finish_dispatch(cmd))
}

/// FILLETRAD, TRIMMODE, OFFSETDIST and the like.
fn setvar_command_default(
    app: &mut OpenCADStudio,
    _i: usize,
    name: &String,
    value: &Option<String>,
    cmd: &str,
) -> Option<Task<Message>> {
    app.command_default_setvar(name, value.as_deref());
    Some(app.finish_dispatch(cmd))
}

/// PLINEWID: the width PLINE starts with. PLINE's Width option sets it too.
fn setvar_plinewid(
    app: &mut OpenCADStudio,
    _i: usize,
    name: &String,
    value: &Option<String>,
    cmd: &str,
) -> Option<Task<Message>> {
    use crate::modules::draw::defaults::{get_pline_width, set_pline_width};
    match value.as_deref().map(|v| v.trim().replace(',', ".").parse::<f64>()) {
        Some(Ok(number)) if number.is_finite() && number >= 0.0 => {
            set_pline_width(number);
            let number = crate::entities::prompt_values::length(number);
            app.command_line.push_output(&crate::tf!("{name} = {number}"));
        }
        Some(_) => app.command_line.push_rejection(crate::t!("Requires a number.").as_ref()),
        None => {
            let current = crate::entities::prompt_values::length(get_pline_width());
            app.command_line
                .push_output(crate::tf!("Enter new value for {name} <{current}>:").as_ref());
            app.pending.pending_setvar = Some(name.clone());
        }
    }
    Some(app.finish_dispatch(cmd))
}

/// DONUTID / DONUTOD.
fn setvar_donutid(
    app: &mut OpenCADStudio,
    _i: usize,
    name: &String,
    value: &Option<String>,
    cmd: &str,
) -> Option<Task<Message>> {
    let current = crate::entities::prompt_values::length(if name == "DONUTID" {
        crate::modules::draw::defaults::get_donut_inner_diameter()
    } else {
        crate::modules::draw::defaults::get_donut_outer_diameter()
    });
    if let Some(value) = &value {
        let parsed = value
            .trim()
            .replace(',', ".")
            .parse::<f64>()
            .ok()
            .filter(|number| number.is_finite());
        let valid = parsed.filter(|number| {
            if name == "DONUTID" {
                *number >= 0.0
            } else {
                *number > 0.0
            }
        });
        if let Some(number) = valid {
            if name == "DONUTID" {
                crate::modules::draw::defaults::set_donut_inner_diameter(
                    number,
                );
            } else {
                crate::modules::draw::defaults::set_donut_outer_diameter(
                    number,
                );
            }
            let number = crate::entities::prompt_values::length(number);
            app.command_line
                .push_output(&crate::tf!("{name} = {number}"));
        } else {
            app.command_line.push_rejection(crate::t!(if name == "DONUTID" {
                "SETVAR: DONUTID requires a finite value greater than or equal to zero."
            } else {
                "SETVAR: DONUTOD requires a finite value greater than zero."
            }).as_ref());
        }
    } else {
        app.command_line.push_output(
            crate::tf!("Enter new value for {name} <{current}>:").as_ref(),
        );
        app.pending.pending_setvar = Some(name.clone());
    }
    Some(app.finish_dispatch(cmd))
}

/// Variables whose name, typed on its own, runs a command of that name
/// rather than SETVAR (LTSCALE, CLAYER and PDMODE prompt their own way;
/// the annotation scale, user register and UCSFOLLOW forms are read by
/// their own handlers first).
const OWN_COMMANDS: &[&str] = &[
    "COLORSCHEME",
    "ANNOALLVISIBLE",
    "ANNOAUTOSCALE",
    "CANNOSCALE",
    "CELTSCALE",
    "CELTYPE",
    "CETRANSPARENCY",
    "CLAYER",
    "HPLAYER",
    "LTSCALE",
    "LWDISPLAY",
    "PDMODE",
    "PDSIZE",
    "SAVETIME",
    "TEXTSTYLE",
    "UCSFOLLOW",
    "UCSICON",
    "USERI1",
    "USERI2",
    "USERI3",
    "USERI4",
    "USERI5",
    "USERR1",
    "USERR2",
    "USERR3",
    "USERR4",
    "USERR5",
    "USERS1",
    "USERS2",
    "USERS3",
    "USERS4",
    "USERS5",
];

/// Whether a word typed on its own (`MIRRTEXT 1`) is a variable SETVAR
/// answers: any name in the tables but those with a command of their own.
pub(crate) fn typed_bare(name: &str) -> bool {
    !OWN_COMMANDS.contains(&name)
        && (crate::entities::header_vars::find(name).is_some()
            || find(name).is_some()
            || command_var(name).is_some())
}

/// Rows that answer a command rather than a variable: LOGFILEON and
/// LOGFILEOFF switch LOGFILEMODE, and these and UCSICON have command pages of
/// their own.
const COMMAND_FORMS: &[&str] = &["LOGFILEON", "LOGFILEOFF", "UCSICON"];

/// Every variable name the tables answer: the application's and command
/// rows', the header variables', the dimension and mesh variables'.
pub(crate) fn names() -> Vec<&'static str> {
    let header = crate::entities::header_vars::HEADER_VARS.iter().map(|var| var.name);
    let app = APP_VARS.iter().flat_map(|var| var.names.iter().copied());
    let command = COMMAND_VARS.iter().flat_map(|var| var.names.iter().copied());
    let dimension = crate::entities::dim_override::named_var_names();
    // The Mesh tab's variables, answered by `app::meshing` before SETVAR looks.
    let mesh = crate::modules::mesh::VARS
        .iter()
        .map(|var| var.name)
        .chain(["SURFTAB1", "SURFTAB2"]);
    let mut names: Vec<&str> = header
        .chain(app)
        .chain(command)
        .chain(dimension)
        .chain(mesh)
        .filter(|name| !COMMAND_FORMS.contains(name))
        .collect();
    names.sort_unstable();
    names.dedup();
    names
}

inventory::submit!(crate::modules::registry::VariableNames(names));

/// SETVAR's listing of the variables: every name the registry knows, in
/// alphabetical order, then the read-only ones.
pub(crate) fn listing() -> String {
    let mut names: Vec<&str> = crate::modules::registry::system_variables().collect();
    names.sort_unstable();
    names.dedup();
    format!("SETVAR: {} | CLAYER CELTYPE TEXTSTYLE (read-only)", names.join(" "))
}

/// COMPARE's overlay colours: an index, a
/// colour name or R,G,B.
fn setvar_comparecoloradded(
    app: &mut OpenCADStudio,
    _i: usize,
    name: &String,
    value: &Option<String>,
) -> Outcome {
    {
        let theme = &mut app.theme.model_space;
        let slot = match name.as_str() {
            "COMPARECOLORADDED" => &mut theme.compare_added,
            "COMPARECOLORREMOVED" => &mut theme.compare_removed,
            _ => &mut theme.compare_modified,
        };
        match &value {
            Some(v) => match crate::app::sysvars::parse_edge_color(v) {
                Some(rgb) => {
                    *slot = rgb.unwrap_or([0, 0, 0]);
                    let [r, g, b] = *slot;
                    Ok((format!("{name} = {r},{g},{b}"), true))
                }
                None => {
                    Err("SETVAR: a colour index, name or R,G,B required."
                        .into())
                }
            },
            None => {
                let [r, g, b] = *slot;
                Ok((format!("{name} = {r},{g},{b}"), false))
            }
        }
    }
}

/// Global (not stored in the drawing): fill vs. hollow TrueType text.
/// SETVAR re-tessellates the active tab after a change.
fn setvar_textfill(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
    value: &Option<String>,
) -> Outcome {
    match &value {
        Some(v) => parse_bool(v)
            .map(|b| {
                app.prefs.textfill = b;
                crate::scene::text::sdf_atlas::set_textfill(b);
                (format!("TEXTFILL = {}", b as i32), true)
            })
            .ok_or_else(|| "SETVAR: 0 or 1 required.".into()),
        None => Ok((
            format!("TEXTFILL = {}", app.prefs.textfill as i32),
            false,
        )),
    }
}

/// Typed and shown in degrees, stored in radians.
fn setvar_angbase(
    app: &mut OpenCADStudio,
    i: usize,
    _name: &String,
    value: &Option<String>,
) -> Outcome {
    let h = &mut app.tabs[i].scene.session.document.header;
    match &value {
        Some(v) => match v.parse::<f64>() {
            Ok(deg) if deg.is_finite() => {
                let deg = deg.rem_euclid(360.0);
                h.angle_base = deg.to_radians();
                Ok((format!("ANGBASE = {deg}"), true))
            }
            _ => Err("SETVAR: finite numeric value required.".into()),
        },
        None => {
            Ok((format!("ANGBASE = {}", h.angle_base.to_degrees()), false))
        }
    }
}

/// Only 0 or 1; anything else is refused and
/// asked for again, an accepted value is silent.
fn setvar_splframe(
    app: &mut OpenCADStudio,
    i: usize,
    _name: &String,
    value: &Option<String>,
) -> Outcome {
    let h = &mut app.tabs[i].scene.session.document.header;
    match &value {
        Some(v) => match v.trim() {
            "0" | "1" => {
                h.spline_frame = v.trim() == "1";
                Ok((String::new(), true))
            }
            _ => Err(crate::t!("Requires 0 or 1 only.").into_owned()),
        },
        None => {
            Ok((format!("SPLFRAME = {}", h.spline_frame as i32), false))
        }
    }
}

/// SETVAR's DELOBJ.
fn setvar_delobj(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &String,
    value: &Option<String>,
) -> Outcome {
    match value {
        Some(v) => match v.parse::<i16>().ok().filter(|value| (0..=3).contains(value)) {
            Some(value) => {
                app.prefs.delete_objects = value;
                Ok((format!("DELOBJ = {value}"), true))
            }
            None => Err("SETVAR: integer from 0 to 3 required.".into()),
        },
        None => Ok((format!("DELOBJ = {}", app.prefs.delete_objects), false)),
    }
}

/// SETVAR's ISOLINES.
fn setvar_isolines(
    app: &mut OpenCADStudio,
    i: usize,
    _name: &String,
    value: &Option<String>,
) -> Outcome {
    let h = &mut app.tabs[i].scene.session.document.header;
    match &value {
        Some(v) => v
            .parse::<i16>()
            .map(|x| {
                // Stored values stay inside the range
                // the Options slider can ask for; the
                // consumption sites clamp again for
                // file-sourced headers.
                let x = x.clamp(
                    0,
                    crate::entities::solid3d::MAX_HEADER_ISOLINES,
                );
                h.isolines = x;
                (format!("ISOLINES = {x}"), true)
            })
            .map_err(|_| "SETVAR: integer value required.".into()),
        None => Ok((format!("ISOLINES = {}", h.isolines), false)),
    }
}

/// SETVAR's ATTMODE.
fn setvar_attmode(
    app: &mut OpenCADStudio,
    i: usize,
    _name: &String,
    value: &Option<String>,
) -> Outcome {
    let h = &mut app.tabs[i].scene.session.document.header;
    match &value {
        Some(v) => match v.parse::<i16>() {
            Ok(x @ 0..=2) => {
                h.attribute_visibility = x;
                Ok((format!("ATTMODE = {x}"), true))
            }
            _ => Err("SETVAR: 0, 1 or 2 required.".into()),
        },
        None => {
            Ok((format!("ATTMODE = {}", h.attribute_visibility), false))
        }
    }
}

/// SETVAR's OSMODE.
fn setvar_osmode(
    app: &mut OpenCADStudio,
    i: usize,
    _name: &String,
    value: &Option<String>,
) -> Outcome {
    let h = &mut app.tabs[i].scene.session.document.header;
    match &value {
        Some(v) => v
            .parse::<i32>()
            .ok()
            .filter(|x| *x >= 0)
            .map(|x| {
                h.object_snap_mode = x;
                (format!("OSMODE = {x}"), true)
            })
            .ok_or_else(|| "SETVAR: non-negative integer required.".into()),
        None => Ok((format!("OSMODE = {}", h.object_snap_mode), false)),
    }
}

/// SETVAR's SURFTYPE.
fn setvar_surftype(
    app: &mut OpenCADStudio,
    i: usize,
    _name: &String,
    value: &Option<String>,
) -> Outcome {
    let h = &mut app.tabs[i].scene.session.document.header;
    match &value {
        Some(v) => match v.parse::<i16>() {
            Ok(x @ (5 | 6 | 8)) => {
                h.surface_type = x;
                Ok((format!("SURFTYPE = {x}"), true))
            }
            Ok(_) => Err("SETVAR: value must be 5, 6, or 8.".into()),
            Err(_) => Err("SETVAR: integer value required.".into()),
        },
        None => Ok((format!("SURFTYPE = {}", h.surface_type), false)),
    }
}

/// SETVAR's CMLJUST.
fn setvar_cmljust(
    app: &mut OpenCADStudio,
    i: usize,
    _name: &String,
    value: &Option<String>,
) -> Outcome {
    let h = &mut app.tabs[i].scene.session.document.header;
    match &value {
        Some(v) => match v.parse::<i16>() {
            Ok(x @ 0..=2) => {
                h.multiline_justification = x;
                Ok((format!("CMLJUST = {x}"), true))
            }
            _ => Err("SETVAR: integer value from 0 to 2 required.".into()),
        },
        None => {
            Ok((format!("CMLJUST = {}", h.multiline_justification), false))
        }
    }
}

/// SETVAR's CMLSCALE.
fn setvar_cmlscale(
    app: &mut OpenCADStudio,
    i: usize,
    _name: &String,
    value: &Option<String>,
) -> Outcome {
    let h = &mut app.tabs[i].scene.session.document.header;
    match &value {
        Some(v) => match v.parse::<f64>() {
            Ok(x) if x.is_finite() => {
                let changed = h.multiline_scale != x;
                h.multiline_scale = x;
                Ok((format!("CMLSCALE = {}", prompt_values::decimal(x)), changed))
            }
            _ => Err("SETVAR: finite numeric value required.".into()),
        },
        None => Ok((
            format!("CMLSCALE = {}", prompt_values::decimal(h.multiline_scale)),
            false,
        )),
    }
}

/// SETVAR's CMLSTYLE.
fn setvar_cmlstyle(
    app: &mut OpenCADStudio,
    i: usize,
    _name: &String,
    value: &Option<String>,
) -> Outcome {
    let h = &mut app.tabs[i].scene.session.document.header;
    match &value {
        Some(_) => Err(
            "SETVAR: CMLSTYLE is read-only here — use the MLSTYLE command."
                .into(),
        ),
        None => Ok((format!("CMLSTYLE = {}", h.multiline_style), false)),
    }
}

/// SETVAR's SKETCHINC.
fn setvar_sketchinc(
    app: &mut OpenCADStudio,
    i: usize,
    _name: &String,
    value: &Option<String>,
) -> Outcome {
    let h = &mut app.tabs[i].scene.session.document.header;
    match &value {
        Some(v) => match v.parse::<f64>() {
            Ok(x) if x.is_finite() && x > 0.0 => {
                let changed = h.sketch_increment != x;
                h.sketch_increment = x;
                Ok((format!("SKETCHINC = {}", prompt_values::length(x)), changed))
            }
            _ => Err("SETVAR: positive numeric value required.".into()),
        },
        None => Ok((
            format!("SKETCHINC = {}", prompt_values::length(h.sketch_increment)),
            false,
        )),
    }
}

/// SETVAR's SKPOLY.
fn setvar_skpoly(
    app: &mut OpenCADStudio,
    i: usize,
    _name: &String,
    value: &Option<String>,
) -> Outcome {
    let h = &mut app.tabs[i].scene.session.document.header;
    match &value {
        Some(v) => match v.parse::<i16>() {
            Ok(x @ 0..=2) => {
                let changed = h.sketch_type != x;
                h.sketch_type = x;
                Ok((format!("SKPOLY = {x}"), changed))
            }
            _ => Err("SETVAR: integer value from 0 to 2 required.".into()),
        },
        None => Ok((format!("SKPOLY = {}", h.sketch_type), false)),
    }
}

/// SETVAR's SKTOLERANCE.
fn setvar_sktolerance(
    app: &mut OpenCADStudio,
    i: usize,
    _name: &String,
    value: &Option<String>,
) -> Outcome {
    let h = &mut app.tabs[i].scene.session.document.header;
    match &value {
        Some(v) => match v.parse::<f64>() {
            Ok(x) if x.is_finite() && (0.0..=1.0).contains(&x) => {
                let changed = h.sketch_tolerance != x;
                h.sketch_tolerance = x;
                Ok((
                    format!("SKTOLERANCE = {}", prompt_values::decimal(x)),
                    changed,
                ))
            }
            _ => Err("SETVAR: numeric value from 0 to 1 required.".into()),
        },
        None => Ok((
            format!(
                "SKTOLERANCE = {}",
                prompt_values::decimal(h.sketch_tolerance)
            ),
            false,
        )),
    }
}

/// SETVAR's CLAYER.
fn setvar_clayer(
    app: &mut OpenCADStudio,
    i: usize,
    _name: &String,
    value: &Option<String>,
) -> Outcome {
    let h = &mut app.tabs[i].scene.session.document.header;
    match &value {
        Some(_) => Err(
            "SETVAR: CLAYER is read-only here — use the CLAYER command."
                .into(),
        ),
        None => Ok((format!("CLAYER = {}", h.current_layer_name), false)),
    }
}

/// SETVAR's CELTYPE.
fn setvar_celtype(
    app: &mut OpenCADStudio,
    i: usize,
    _name: &String,
    value: &Option<String>,
) -> Outcome {
    let h = &mut app.tabs[i].scene.session.document.header;
    match &value {
        Some(_) => {
            Err("SETVAR: CELTYPE is read-only here — use LINETYPE SET."
                .into())
        }
        None => {
            Ok((format!("CELTYPE = {}", h.current_linetype_name), false))
        }
    }
}

/// SETVAR's TEXTSTYLE.
fn setvar_textstyle(
    app: &mut OpenCADStudio,
    i: usize,
    _name: &String,
    value: &Option<String>,
) -> Outcome {
    let h = &mut app.tabs[i].scene.session.document.header;
    match &value {
        Some(_) => Err(
            "SETVAR: TEXTSTYLE is read-only here — use the STYLE command."
                .into(),
        ),
        None => Ok((
            format!("TEXTSTYLE = {}", h.current_text_style_name),
            false,
        )),
    }
}

/// FRAME and the frame variables of each kind (IMAGEFRAME, PDFFRAME, ...):
/// whether attached images, underlays, wipeouts and clip boundaries show
/// and plot their frame.
fn setvar_frame(
    app: &mut OpenCADStudio,
    i: usize,
    name: &String,
    value: &Option<String>,
    cmd: &str,
) -> Option<Task<Message>> {
    let frame_kind = crate::scene::frame::kind_for_name(name);
        let current = frame_kind.map_or_else(
            || crate::scene::frame::master_mode(&app.tabs[i].scene.session.document, app.prefs.image_frame),
            |kind| crate::scene::frame::mode(&app.tabs[i].scene.session.document, kind, app.prefs.image_frame),
        );
        match &value {
            Some(value) => match value.parse::<i16>() {
                // What FRAME reads as when the kinds differ: they keep their own.
                Ok(3) if frame_kind.is_none() => {}
                Ok(mode @ 0..=2) => {
                    // A value equal to the profile's still lands in a drawing
                    // that has none of its own, so the file carries it.
                    let changed_kinds: Vec<_> = frame_kind
                        .map_or_else(|| crate::scene::frame::ALL_KINDS.to_vec(), |kind| vec![kind])
                        .into_iter()
                        .filter(|kind| {
                            crate::scene::frame::needs_write(
                                &app.tabs[i].scene.session.document,
                                *kind,
                                mode,
                                app.prefs.image_frame,
                            )
                        })
                        .collect();
                    if !changed_kinds.is_empty() {
                        app.push_undo_snapshot(i, name);
                        if let Some(kind) = frame_kind {
                            crate::scene::frame::set_mode(
                                &mut app.tabs[i].scene.session.document,
                                kind,
                                mode,
                            );
                        } else {
                            crate::scene::frame::set_master_mode(
                                &mut app.tabs[i].scene.session.document,
                                mode,
                                app.prefs.image_frame,
                            );
                        }
                        let changes: Vec<_> = app.tabs[i]
                            .scene
                            .session.document
                            .entities()
                            .filter_map(|entity| {
                                changed_kinds
                                    .iter()
                                    .any(|kind| {
                                        crate::scene::frame::affected(entity, *kind)
                                    })
                                    .then_some((
                                        entity.common().handle,
                                        crate::scene::ChangeKind::Modified,
                                    ))
                            })
                            .collect();
                        if !changes.is_empty() {
                            // One in a block is drawn by the references of the
                            // block, from the lines kept of it.
                            app.tabs[i].scene.bump_entities_with_block_deps(
                                &changes,
                                &[],
                                &[],
                                false,
                            );
                        }
                        app.tabs[i].dirty = true;
                        // IMAGEFRAME (and FRAME, which sets it) also lands in
                        // the profile.
                        if frame_kind.is_none_or(|kind| kind == crate::scene::frame::FrameKind::Image) {
                            app.prefs.image_frame = mode;
                            app.sync_display_options();
                        }
                        app.save_config();
                    }
                    app.command_line
                        .push_output(crate::t!("Regenerating model.").as_ref());
                }
                // Out of range: say so and ask again.
                _ => {
                    app.command_line.push_rejection(
                        crate::t!("Requires an integer between 0 and 2.").as_ref(),
                    );
                    app.command_line.push_output(
                        crate::tf!("Enter new value for {name} <{current}>:")
                            .as_ref(),
                    );
                    app.pending.pending_setvar = Some(name.clone());
                }
            },
            None => {
                app.command_line.push_output(
                    crate::tf!("Enter new value for {name} <{current}>:").as_ref(),
                );
                app.pending.pending_setvar = Some(name.clone());
            }
        }
        Some(app.finish_dispatch(cmd))
    
}

/// The centre mark and centre line settings (CENTEREXE, CENTERLAYER, ...).
fn setvar_center(
    app: &mut OpenCADStudio,
    i: usize,
    name: &String,
    value: &Option<String>,
    cmd: &str,
) -> Option<Task<Message>> {
    let task = app.center_setvar(name, value.as_deref(), i);
    let done = app.finish_dispatch(cmd);
    Some(Task::batch([task, done]))
}

/// The user registers USERI1-5, USERR1-5 and USERS1-5, kept with the drawing.
fn setvar_user_register(
    app: &mut OpenCADStudio,
    i: usize,
    name: &String,
    value: &Option<String>,
    cmd: &str,
) -> Option<Task<Message>> {
    let name = name.clone();
    let value = value.clone();
    let Some((kind, slot)) = user_register(&name) else {
        return None;
    };
    app.user_register_setvar(i, kind, slot, value.as_deref());
    Some(app.finish_dispatch(cmd))
}

/// REVCLOUD's settings (arc length, variance, creation mode, grips).
fn setvar_revcloud(
    app: &mut OpenCADStudio,
    i: usize,
    name: &String,
    value: &Option<String>,
    cmd: &str,
) -> Option<Task<Message>> {
    let name = name.clone();
    let value = value.clone();
    if !app.revcloud_setvar(&name, value.as_deref(), i) {
        return None;
    }
    Some(app.finish_dispatch(cmd))
}

/// Point cloud settings, kept with the drawing.
fn setvar_point_cloud(
    app: &mut OpenCADStudio,
    i: usize,
    name: &String,
    value: &Option<String>,
    cmd: &str,
) -> Option<Task<Message>> {
    let name = name.clone();
    let value = value.clone();
    let Some(setting) = crate::scene::model::point_cloud::setting(&name) else {
        return None;
    };
    let document = &app.tabs[i].scene.session.document;
    let current =
        crate::scene::model::point_cloud::setting_value(document, setting);
    match value.as_deref().map(|value| setting.check(value)) {
        Some(Ok(new)) => {
            if new != current {
                crate::io::set_drawing_variable(
                    &mut app.tabs[i].scene.session.document,
                    setting.name,
                    &new.to_string(),
                );
                app.tabs[i].scene.bump_geometry();
                app.tabs[i].dirty = true;
            }
        }
        // Refused: say why, and ask again unless the value ends it.
        Some(Err(refusal)) => {
            for line in &refusal.lines {
                app.command_line.push_rejection(line);
            }
            if refusal.ask_again {
                app.command_line.push_output(
                    &crate::ui::command_line::value_prompt(&name, &current),
                );
                app.pending.pending_setvar = Some(name.clone());
            }
        }
        None => {
            app.command_line.push_output(
                &crate::ui::command_line::value_prompt(&name, &current),
            );
            app.pending.pending_setvar = Some(name.clone());
        }
    }
    Some(app.finish_dispatch(cmd))
}

/// LAYOUTCREATEVIEWPORT and PICKLOCKED, switches of the application.
fn setvar_layout_switches(
    app: &mut OpenCADStudio,
    _i: usize,
    name: &String,
    value: &Option<String>,
    cmd: &str,
) -> Option<Task<Message>> {
    let name = name.clone();
    let value = value.clone();
    if !(matches!(name.as_str(), "LAYOUTCREATEVIEWPORT" | "PICKLOCKED")) {
        return None;
    }
    // A profile switch shown and taken as ON / OFF or 1 / 0.
    let pick_locked = name == "PICKLOCKED";
    let is_on = if pick_locked {
        app.prefs.pick_locked
    } else {
        app.prefs.layout_create_viewport
    };
    let current = if is_on { "ON" } else { "OFF" };
    let parsed = value.as_deref().map(|v| {
        match v
            .trim()
            .trim_start_matches('_')
            .to_ascii_uppercase()
            .as_str()
        {
            "1" | "ON" => Some(true),
            "0" | "OFF" => Some(false),
            _ => None,
        }
    });
    match parsed {
        Some(Some(on)) => {
            if is_on != on {
                if pick_locked {
                    app.set_pick_locked(on);
                    // What is already selected on a locked
                    // layer leaves the selection with it.
                    if !on {
                        for tab in &mut app.tabs {
                            let locked: Vec<_> = tab
                                .scene
                                .selected_entities()
                                .into_iter()
                                .map(|(handle, _)| handle)
                                .filter(|&h| tab.scene.is_layer_locked(h))
                                .collect();
                            tab.scene.deselect_entities(&locked);
                        }
                    }
                } else {
                    app.set_layout_create_viewport(on);
                }
                app.save_config();
            }
        }
        Some(None) => {
            app.command_line.push_rejection(
                crate::t!("Requires 0 or 1 only, or option keyword.").as_ref(),
            );
            app.command_line.push_output(
                &crate::ui::command_line::value_prompt(&name, &current),
            );
            app.pending.pending_setvar = Some(name.clone());
        }
        None => {
            app.command_line.push_output(
                &crate::ui::command_line::value_prompt(&name, &current),
            );
            app.pending.pending_setvar = Some(name.clone());
        }
    }
    Some(app.finish_dispatch(cmd))
}

/// Switches kept with the drawing. XREFOVERRIDE 1 draws every object of an
/// xref with the properties of its layer, as if they were ByLayer;
/// GEOMARKERVISIBILITY 0 hides the marker of the geographic location.
fn setvar_drawing_switch(
    app: &mut OpenCADStudio,
    i: usize,
    name: &String,
    value: &Option<String>,
    cmd: &str,
) -> Option<Task<Message>> {
    let name = name.clone();
    let document = &app.tabs[i].scene.session.document;
    let on = if name == "GEOMARKERVISIBILITY" {
        crate::scene::scene_markers::shows_geographic_marker(document)
    } else {
        crate::io::drawing_variable(document, &name).is_some_and(|value| value.trim() == "1")
    };
    let current = if on { "1" } else { "0" };
    match value.as_deref().map(str::trim) {
        Some(new @ ("0" | "1")) => {
            if new != current {
                crate::io::set_drawing_variable(
                    &mut app.tabs[i].scene.session.document,
                    &name,
                    new,
                );
                app.tabs[i].scene.bump_geometry();
                app.tabs[i].dirty = true;
            }
        }
        Some(_) => {
            app.command_line
                .push_rejection(crate::t!("Requires 0 or 1 only, or option keyword.").as_ref());
            app.command_line
                .push_output(&crate::ui::command_line::value_prompt(&name, &current));
            app.pending.pending_setvar = Some(name);
        }
        None => {
            app.command_line
                .push_output(&crate::ui::command_line::value_prompt(&name, &current));
            app.pending.pending_setvar = Some(name);
        }
    }
    Some(app.finish_dispatch(cmd))
}

/// TXT2MTXT's settings, kept in the user profile.
fn setvar_txt2mtxt(
    app: &mut OpenCADStudio,
    _i: usize,
    name: &String,
    value: &Option<String>,
    cmd: &str,
) -> Option<Task<Message>> {
    let name = name.clone();
    let value = value.clone();
    let Some(field) = (match name.as_str() {
        "TXT2MTXTCOMBINEMTEXT" => Some(0),
        "TXT2MTXTTEXTORDER" => Some(1),
        "TXT2MTXTWORDWRAP" => Some(2),
        "TXT2MTXTLINESPACING" => Some(3),
        _ => None,
    }) else {
        return None;
    };
    // TXT2MTXT's profile settings: 0 / 1 (TEXTORDER 1 =
    // selection order).
    let s = &mut app.prefs.txt2mtxt;
    let slot = match field {
        0 => &mut s.combine,
        1 => &mut s.select_order,
        2 => &mut s.word_wrap,
        _ => &mut s.uniform_spacing,
    };
    let current = i16::from(*slot);
    match value
        .as_deref()
        .map(|v| v.trim().parse::<i16>().ok().filter(|v| (0..=1).contains(v)))
    {
        Some(Some(mode)) => {
            if current != mode {
                *slot = mode == 1;
                app.save_config();
            }
        }
        Some(None) => {
            app.command_line
                .push_rejection(crate::t!("Requires 0 or 1 only.").as_ref());
            app.command_line.push_output(
                &crate::ui::command_line::value_prompt(&name, &current),
            );
            app.pending.pending_setvar = Some(name.clone());
        }
        None => {
            app.command_line.push_output(
                &crate::ui::command_line::value_prompt(&name, &current),
            );
            app.pending.pending_setvar = Some(name.clone());
        }
    }
    Some(app.finish_dispatch(cmd))
}

/// PELLIPSE: whether ELLIPSE draws a polyline, kept in the drawing.
fn setvar_pellipse(
    app: &mut OpenCADStudio,
    i: usize,
    name: &String,
    value: &Option<String>,
    cmd: &str,
) -> Option<Task<Message>> {
    let name = name.clone();
    let value = value.clone();
    if name != "PELLIPSE" {
        return None;
    }
    use crate::modules::draw::defaults;
    // Saved in the drawing (DWG header); ELLIPSE reads it.
    let header = &app.tabs[i].scene.session.document.header;
    let current = i16::from(header.create_ellipse_as_polyline);
    let prompt = crate::ui::command_line::value_prompt("PELLIPSE", &current);
    match value
        .as_deref()
        .map(|v| v.trim().parse::<i16>().ok().filter(|v| (0..=1).contains(v)))
    {
        Some(Some(mode)) => {
            let header = &mut app.tabs[i].scene.session.document.header;
            if header.create_ellipse_as_polyline != (mode == 1) {
                header.create_ellipse_as_polyline = mode == 1;
                app.tabs[i].dirty = true;
            }
            defaults::set_pellipse(mode == 1);
        }
        Some(None) => {
            app.command_line
                .push_rejection(crate::t!("Requires 0 or 1 only.").as_ref());
            app.command_line.push_output(&prompt);
            app.pending.pending_setvar = Some(name.clone());
        }
        None => {
            app.command_line.push_output(&prompt);
            app.pending.pending_setvar = Some(name.clone());
        }
    }
    Some(app.finish_dispatch(cmd))
}

/// `USERI1`..`USERI5`, `USERR1`..`USERR5`, `USERS1`..`USERS5`: the register
/// kind (`I`, `R` or `S`) and its index 0..=4.
pub(crate) fn user_register(name: &str) -> Option<(char, usize)> {
    let rest = name.strip_prefix("USER")?;
    let mut chars = rest.chars();
    let kind = chars.next().filter(|c| matches!(c, 'I' | 'R' | 'S'))?;
    let slot = match chars.as_str() {
        "1" => 0,
        "2" => 1,
        "3" => 2,
        "4" => 3,
        "5" => 4,
        _ => return None,
    };
    Some((kind, slot))
}

/// A variable family's handler takes the bare form, `NAME [value]`.
fn bare(name: &str, value: &Option<String>) -> String {
    match value {
        Some(value) => format!("{name} {value}"),
        None => name.to_string(),
    }
}

/// The plot preferences and the current layout (`commands::plotvars`).
fn setvar_plot(
    app: &mut OpenCADStudio,
    i: usize,
    name: &String,
    value: &Option<String>,
    _cmd: &str,
) -> Option<Task<Message>> {
    app.dispatch_plotvars(&bare(name, value), i)
}

/// The block variables (`commands::blockvars`).
fn setvar_block(
    app: &mut OpenCADStudio,
    i: usize,
    name: &String,
    value: &Option<String>,
    _cmd: &str,
) -> Option<Task<Message>> {
    app.dispatch_blockvars(&bare(name, value), i)
}

/// The Block Editor's settings (`commands::block_editor_vars`). They are
/// answered before a running command ends, `SETVAR` form included, so this
/// row serves the listing and the lookups.
fn setvar_block_editor(
    app: &mut OpenCADStudio,
    i: usize,
    name: &String,
    value: &Option<String>,
    _cmd: &str,
) -> Option<Task<Message>> {
    app.dispatch_block_editor_vars(&bare(name, value), i)
}

/// UCSFOLLOW, kept with the viewport (`commands::ucsfollow`).
fn setvar_ucsfollow(
    app: &mut OpenCADStudio,
    i: usize,
    name: &String,
    value: &Option<String>,
    _cmd: &str,
) -> Option<Task<Message>> {
    app.dispatch_ucsfollow(&bare(name, value), i)
}

/// Variables that are commands as well: SETVAR hands them their value as the
/// command takes it (#5849).
fn setvar_of_command(
    app: &mut OpenCADStudio,
    i: usize,
    name: &String,
    value: &Option<String>,
    _cmd: &str,
) -> Option<Task<Message>> {
    let Some(value) = value.as_deref().map(str::trim) else {
        let current = app.setting_text(i, name).unwrap_or_default();
        app.command_line
            .push_output(&crate::tf!("Enter new value for {name} <{current}>:"));
        app.pending.pending_setvar = Some(name.clone());
        return Some(Task::none());
    };
    // Bit 1 shows the icon, bit 2 puts it at the origin.
    let steps: &[&str] = match (name.as_str(), value) {
        ("UCSICON", "0") => &["OFF"],
        ("UCSICON", "1") => &["NOORIGIN"],
        ("UCSICON", "2") => &["ORIGIN", "OFF"],
        ("UCSICON", "3") => &["ORIGIN"],
        _ => &[value],
    };
    let tasks: Vec<_> = steps
        .iter()
        .filter_map(|step| {
            app.try_dispatch_command(
                &format!("{name} {step}"),
                crate::app::commands::CommandSource::Program,
            )
        })
        .collect();
    Some(Task::batch(tasks))
}

/// The view, grid, snap and tracking variables kept by the application:
/// PERSPECTIVE, GRIDMODE, GRIDUNIT, QPMODE, QPLOCATION (#1524, #1618),
/// SNAPMODE, SNAPUNIT, SNAPTYPE, SNAPISOPAIR, POLARANG, POLARMODE and FACETRES (#5849).
fn setvar_view_grid(
    app: &mut OpenCADStudio,
    i: usize,
    name: &String,
    value: &Option<String>,
    _cmd: &str,
) -> Option<Task<Message>> {
    let name = name.clone();
    let value = value.as_deref();
    let current = match name.as_str() {
        "PERSPECTIVE" => {
            let persp = app.tabs[i].scene.view_state.camera.borrow().projection
                == crate::scene::Projection::Perspective;
            (persp as i32).to_string()
        }
        "GRIDMODE" => (app.panels_shown.show_grid as i32).to_string(),
        "QPMODE" => app.quick_properties_mode().to_string(),
        "QPLOCATION" => (app.prefs.quick_properties_float as i32).to_string(),
        "SNAPMODE" | "SNAPTYPE" | "SNAPISOPAIR" | "POLARANG" | "POLARMODE" | "FACETRES" => {
            app.setting_text(i, &name).unwrap_or_default()
        }
        // A prompt default, so the prompt helper: every place, and the
        // inches kept whatever DIMZIN says (`<1'-0",6">`).
        _ => {
            let spacing = app.tabs[i].scene.active_view_spacing();
            let [x, y] = if name == "SNAPUNIT" { spacing.snap } else { spacing.grid };
            format!(
                "{},{}",
                crate::entities::prompt_values::length(x),
                crate::entities::prompt_values::length(y),
            )
        }
    };
    let Some(value) = value else {
        app.command_line
            .push_output(&crate::tf!("Enter new value for {name} <{current}>:"));
        app.pending.pending_setvar = Some(name);
        return Some(Task::none());
    };
    match (name.as_str(), value) {
        ("PERSPECTIVE", "0" | "1") => {
            return Some(Task::done(Message::RenderMenu(RenderMenuMsg::SetProjection(value == "0"))));
        }
        ("GRIDMODE", "0" | "1") => {
            if (value == "1") != app.panels_shown.show_grid {
                return Some(Task::done(Message::StatusBar(StatusBarMsg::ToggleGrid)));
            }
        }
        // 0 keeps which of the two it was, for the button that turns it on.
        ("QPMODE", "0" | "1" | "2") => {
            if value != "0" {
                app.prefs.quick_properties_listed = value == "2";
                app.persist_settings_if_changed();
            }
            if (value != "0") != app.prefs.quick_properties {
                return Some(Task::done(Message::StatusBar(StatusBarMsg::ToggleQuickProperties)));
            }
        }
        ("QPLOCATION", "0" | "1") => {
            if (value == "1") != app.prefs.quick_properties_float {
                app.prefs.quick_properties_float = value == "1";
                app.persist_settings_if_changed();
            }
        }
        ("SNAPMODE", "0" | "1") => {
            if (value == "1") != app.snapper.grid_snap() {
                return Some(app.update(Message::StatusBar(StatusBarMsg::ToggleGridSnap)));
            }
        }
        ("SNAPTYPE", "0" | "1") => {
            if (value == "1") != app.prefs.isometric_drafting {
                return Some(app.update(Message::StatusBar(StatusBarMsg::ToggleIsometricDrafting)));
            }
        }
        ("POLARMODE", "0" | "1") => {
            app.prefs.polar_relative = value == "1";
            app.persist_settings_if_changed();
        }
        // The pair alone: SNAPTYPE turns isometric drafting on.
        ("SNAPISOPAIR", _) => {
            use crate::app::settings::IsoPlane;
            app.prefs.iso_plane = match value {
                "0" => IsoPlane::Left,
                "1" => IsoPlane::Top,
                "2" => IsoPlane::Right,
                _ => {
                    let (min, max) = (0, 2);
                    app.command_line.push_rejection(&crate::tf!(
                        "Requires an integer between {min} and {max}."
                    ));
                    return Some(Task::none());
                }
            };
            app.sync_iso_axes();
            app.persist_settings_if_changed();
        }
        ("POLARANG" | "FACETRES", _) => {
            let range = if name == "POLARANG" { 0.01..=360.0 } else { 0.01..=10.0 };
            let Some(number) = value.parse::<f64>().ok().filter(|v| range.contains(v)) else {
                app.command_line.push_rejection(crate::t!("Requires a number.").as_ref());
                return Some(Task::none());
            };
            if name == "POLARANG" {
                app.prefs.polar_increment_deg = number as f32;
                app.persist_settings_if_changed();
            } else if app.tabs[i].scene.session.document.header.facet_resolution != number {
                app.tabs[i].scene.session.document.header.facet_resolution = number;
                app.tabs[i].dirty = true;
                app.tabs[i].scene.rebuild_derived_caches();
            }
        }
        ("GRIDUNIT" | "SNAPUNIT", _) => {
            let mut parts = value
                .split(',')
                .map(crate::ui::window::drafting_settings::parse_snap_spacing);
            let x = parts.next().flatten();
            let y = match parts.next() {
                Some(p) => p,
                None => x,
            };
            let (Some(x), Some(y)) = (x, y) else {
                app.command_line.push_rejection(
                    crate::t!("Requires two positive values (x,y) or one for both.")
                        .as_ref(),
                );
                return Some(Task::none());
            };
            let mut spacing = app.tabs[i].scene.active_view_spacing();
            if name == "SNAPUNIT" {
                spacing.snap = [x, y];
            } else {
                spacing.grid = [x, y];
            }
            app.set_view_spacing(i, spacing);
        }
        _ => app
            .command_line
            .push_rejection(crate::t!("Requires 0 or 1").as_ref()),
    }
    Some(Task::none())
}

/// COLORSCHEME, the interface theme (`commands::view`).
fn setvar_colorscheme(
    app: &mut OpenCADStudio,
    i: usize,
    name: &String,
    value: &Option<String>,
    _cmd: &str,
) -> Option<Task<Message>> {
    app.dispatch_families(&bare(name, value), i)
}
