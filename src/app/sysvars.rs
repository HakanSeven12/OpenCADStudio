//! The system variables kept in the application's settings rather than in
//! the drawing: the view, selection, grip, cursor and command-line options.
//! SETVAR reads and writes them through this table; each row names the
//! variables and the function that answers for them.

use super::*;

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
        names: &["DYNPIFORMAT", "DYNPICOORDS", "DYNPIVIS"],
        run: setvar_dynpiformat,
    },
    AppVar {
        names: &["ZOOMWHEEL"],
        run: setvar_zoomwheel,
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
        names: &["PICKADD", "PICKAUTO", "PICKDRAG", "PICKFIRST"],
        run: setvar_pickadd,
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
        names: &["HPASSOC"],
        run: setvar_hpassoc,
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
        names: &["COMMANDLINEFADETIME"],
        run: setvar_commandlinefadetime,
    },
];

/// The application-setting variable called `name` (upper case), if it is one.
pub(crate) fn find(name: &str) -> Option<&'static AppVar> {
    APP_VARS.iter().find(|var| var.names.contains(&name))
}

/// A boolean given as 0/1 or ON/OFF.
#[allow(dead_code)]
fn parse_bool(s: &str) -> Option<bool> {
    match s.to_uppercase().as_str() {
        "1" | "ON" | "TRUE" => Some(true),
        "0" | "OFF" | "FALSE" => Some(false),
        _ => None,
    }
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
                app.dyn_mode = mode;
                app.dyn_input = mode > 0;
                Ok((format!("DYNMODE = {mode}"), true))
            }
            _ => Err("SETVAR: integer from -3 to 3 required.".into()),
        },
        None => Ok((format!("DYNMODE = {}", app.dyn_mode), false)),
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
            "DYNPIFORMAT" => &mut app.dyn_pointer_cartesian,
            "DYNPICOORDS" => &mut app.dyn_pointer_absolute,
            _ => &mut app.dyn_pointer_on_type,
        };
        // DYNPIVIS is 1 by default, so its flag reads inverted.
        let inverted = name == "DYNPIVIS";
        match &value {
            Some(v) => match v.trim() {
                "0" | "1" => {
                    *flag = (v.trim() == "1") != inverted;
                    app.dyn_coord_absolute = app.dyn_pointer_absolute;
                    app.dyn_coord_wcs = false;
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
                app.zoom_wheel_reversed = reversed;
                Ok((format!("ZOOMWHEEL = {}", reversed as i32), true))
            }
            None => Err("SETVAR: 0 or 1 required.".into()),
        },
        None => Ok((
            format!("ZOOMWHEEL = {}", app.zoom_wheel_reversed as i32),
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
                app.zoom_factor = factor;
                Ok((format!("ZOOMFACTOR = {factor}"), true))
            }
            _ => Err(format!(
                "SETVAR: integer from {} to {} required.",
                crate::app::settings::ZOOM_FACTOR_MIN,
                crate::app::settings::ZOOM_FACTOR_MAX
            )),
        },
        None => Ok((format!("ZOOMFACTOR = {}", app.zoom_factor), false)),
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
                    app.right_click_mode = if bits == 0 {
                        RightClickMode::EnterFirst
                    } else if bits & 16 != 0 {
                        RightClickMode::TimeSensitive
                    } else {
                        RightClickMode::ShortcutMenu
                    };
                    Ok((
                        format!(
                            "SHORTCUTMENU = {}",
                            code(app.right_click_mode)
                        ),
                        true,
                    ))
                }
                _ => Err("SETVAR: integer from 0 to 31 required.".into()),
            },
            None => Ok((
                format!("SHORTCUTMENU = {}", code(app.right_click_mode)),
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
                app.right_click_hold_ms = ms;
                Ok((format!("SHORTCUTMENUDURATION = {ms}"), true))
            }
            _ => Err("SETVAR: integer from 100 to 1000 required.".into()),
        },
        None => Ok((
            format!("SHORTCUTMENUDURATION = {}", app.right_click_hold_ms),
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
                app.quad = on;
                Ok((format!("QUAD = {}", on as i32), true))
            }
            None => Err("SETVAR: 0 or 1 required.".into()),
        },
        None => Ok((format!("QUAD = {}", app.quad as i32), false)),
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
                app.quad_width = width;
                Ok((format!("QUADWIDTH = {width}"), true))
            }
            _ => Err(format!(
                "SETVAR: integer from {} to {} required.",
                crate::app::settings::QUAD_WIDTH_MIN,
                crate::app::settings::QUAD_WIDTH_MAX
            )),
        },
        None => Ok((format!("QUADWIDTH = {}", app.quad_width), false)),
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
                app.quad_command_launch = on;
                Ok((format!("QUADCOMMANDLAUNCH = {}", on as i32), true))
            }
            None => Err("SETVAR: 0 or 1 required.".into()),
        },
        None => Ok((
            format!(
                "QUADCOMMANDLAUNCH = {}",
                app.quad_command_launch as i32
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
                app.cursor_size = size;
                Ok((format!("CURSORSIZE = {size}"), true))
            }
            _ => Err("SETVAR: integer from 1 to 100 required.".into()),
        },
        None => Ok((format!("CURSORSIZE = {}", app.cursor_size), false)),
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
                if app.pick_add {
                    1 + u8::from(app.pick_add_retains)
                } else {
                    0
                },
                2,
            ),
            "PICKAUTO" => (app.pick_auto, 7),
            "PICKDRAG" => (app.pick_drag_mode, 2),
            _ => (u8::from(app.pick_first), 1),
        };
        match &value {
            None => Ok((format!("{name} = {current}"), false)),
            Some(value) => match value.parse::<u8>() {
                Ok(value) if value <= max => {
                    match name.as_str() {
                        "PICKADD" => {
                            app.pick_add = value != 0;
                            app.pick_add_retains = value == 2;
                        }
                        "PICKAUTO" => app.pick_auto = value,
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
                app.pick_box = size;
                Ok((format!("PICKBOX = {size}"), true))
            }
            _ => Err("SETVAR: integer from 0 to 50 required.".into()),
        },
        None => Ok((format!("PICKBOX = {}", app.pick_box), false)),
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
            app.show_menu_bar = v == "1";
            Ok((format!("MENUBAR = {v}"), true))
        }
        Some(_) => Err("SETVAR: 0 or 1 required.".into()),
        None => Ok((
            format!("MENUBAR = {}", u8::from(app.show_menu_bar)),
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
            app.status_bar_hidden = v == "0";
            Ok((format!("STATUSBAR = {v}"), true))
        }
        Some(_) => Err("SETVAR: 0 or 1 required.".into()),
        None => Ok((
            format!("STATUSBAR = {}", u8::from(!app.status_bar_hidden)),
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
            app.hatch_associative = v == "1";
            Ok((format!("HPASSOC = {v}"), true))
        }
        Some(_) => Err("SETVAR: 0 or 1 required.".into()),
        None => Ok((
            format!("HPASSOC = {}", u8::from(app.hatch_associative)),
            false,
        )),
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
                app.hatch_gap_tolerance = v;
                Ok((format!("HPGAPTOL = {v}"), true))
            }
            Some(_) => {
                Err(format!("SETVAR: value must be between 0 and {max}."))
            }
            None => Ok((
                format!("HPGAPTOL = {}", app.hatch_gap_tolerance),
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
                app.cursor_type =
                    crate::app::settings::CursorType::Crosshair;
                Ok(("CURSORTYPE = 0".to_string(), true))
            }
            "1" => {
                app.cursor_type =
                    crate::app::settings::CursorType::Pointer;
                Ok(("CURSORTYPE = 1".to_string(), true))
            }
            _ => Err("SETVAR: 0 or 1 required.".into()),
        },
        None => Ok((
            format!(
                "CURSORTYPE = {}",
                i32::from(
                    app.cursor_type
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
                if app.ui_theme.name == "Custom" {
                    app.saved_custom_palette = Some(app.ui_theme.palette);
                }
                app.ui_theme.name = iced::Theme::Dark.to_string();
                app.ui_theme.palette =
                    crate::app::config::UiThemePalette::from_iced(
                        iced::Theme::Dark.seed(),
                    );
                app.theme_color_inputs =
                    app.ui_theme.palette.hex_values();
                app.active_theme = iced::Theme::Dark;
                app.sync_model_space_theme(true);
                Ok(("COLORTHEME = 0 (Dark)".to_string(), true))
            }
            "1" => {
                if app.ui_theme.name == "Custom" {
                    app.saved_custom_palette = Some(app.ui_theme.palette);
                }
                app.ui_theme.name = iced::Theme::Light.to_string();
                app.ui_theme.palette =
                    crate::app::config::UiThemePalette::from_iced(
                        iced::Theme::Light.seed(),
                    );
                app.theme_color_inputs =
                    app.ui_theme.palette.hex_values();
                app.active_theme = iced::Theme::Light;
                app.sync_model_space_theme(true);
                Ok(("COLORTHEME = 1 (Light)".to_string(), true))
            }
            _ => Err("SETVAR: 0 (Dark) or 1 (Light) required.".into()),
        },
        None => {
            let bg = app.ui_theme.palette.background;
            let lum = 0.299 * (bg[0] as f32)
                + 0.587 * (bg[1] as f32)
                + 0.114 * (bg[2] as f32);
            let code = if lum > 128.0 { 1 } else { 0 };
            Ok((
                format!("COLORTHEME = {code} ({})", app.ui_theme.name),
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
                app.model_space.selection_area = false;
                app.sync_model_space_theme(false);
                Ok(("SELECTIONAREA = 0".to_string(), true))
            }
            "1" => {
                app.model_space.selection_area = true;
                app.sync_model_space_theme(false);
                Ok(("SELECTIONAREA = 1".to_string(), true))
            }
            _ => Err("SETVAR: 0 or 1 required.".into()),
        },
        None => Ok((
            format!(
                "SELECTIONAREA = {}",
                if app.model_space.selection_area {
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
                app.model_space.selection_opacity = op;
                app.sync_model_space_theme(false);
                Ok((format!("SELECTIONAREAOPACITY = {op}"), true))
            }
            _ => Err("SETVAR: integer from 0 to 100 required.".into()),
        },
        None => Ok((
            format!(
                "SELECTIONAREAOPACITY = {}",
                app.model_space.selection_opacity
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
                    Some(!app.model_space.viewport_hover_highlight)
                }
                _ => None,
            };
            match on {
                Some(on) => {
                    app.model_space.viewport_hover_highlight = on;
                    Ok((format!("VPHIGHLIGHT = {}", on as u8), true))
                }
                None => Err("SETVAR: 0 or 1 required.".into()),
            }
        }
        None => Ok((
            format!(
                "VPHIGHLIGHT = {}",
                app.model_space.viewport_hover_highlight as u8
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
                app.model_space.viewport_hover_opacity = op;
                Ok((format!("VPHIGHLIGHTOPACITY = {op}"), true))
            }
            _ => Err("SETVAR: integer from 0 to 100 required.".into()),
        },
        None => Ok((
            format!(
                "VPHIGHLIGHTOPACITY = {}",
                app.model_space.viewport_hover_opacity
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
                app.model_space.selection_effect = false;
                app.sync_model_space_theme(false);
                Ok(("SELECTIONEFFECT = 0".to_string(), true))
            }
            "1" => {
                app.model_space.selection_effect = true;
                app.sync_model_space_theme(false);
                Ok(("SELECTIONEFFECT = 1".to_string(), true))
            }
            _ => Err("SETVAR: 0 or 1 required.".into()),
        },
        None => Ok((
            format!(
                "SELECTIONEFFECT = {}",
                if app.model_space.selection_effect {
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
                    app.model_space.selection_highlight_color = color;
                    app.sync_model_space_theme(false);
                    Ok((format!("SELECTIONEFFECTCOLOR = {color}"), true))
                }
                _ => Err("SETVAR: integer from 0 (Theme) to 255 required."
                    .into()),
            },
            None => Ok((
                format!(
                    "SELECTIONEFFECTCOLOR = {}",
                    app.model_space.selection_highlight_color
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
                    app.model_space.edge_color = rgb;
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
                    shown(app.model_space.edge_color)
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
                app.model_space.edge_smooth = angle;
                app.sync_model_space_theme(false);
                Ok((format!("VSEDGESMOOTH = {angle}"), true))
            }
            _ => Err("SETVAR: a value from 0 to 180 required.".into()),
        },
        None => Ok((
            format!("VSEDGESMOOTH = {}", app.model_space.edge_smooth),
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
            app.model_space.occluded_edges = v == "1";
            app.sync_model_space_theme(false);
            Ok((format!("VSOCCLUDEDEDGES = {v}"), true))
        }
        Some(_) => Err("SETVAR: 0 or 1 required.".into()),
        None => Ok((
            format!(
                "VSOCCLUDEDEDGES = {}",
                u8::from(app.model_space.occluded_edges)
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
                app.model_space.hatch_dialog_mode = mode;
                Ok((format!("HPDLGMODE = {mode}"), true))
            }
            _ => Err("SETVAR: 0, 1 or 2 required.".into()),
        },
        None => Ok((
            format!("HPDLGMODE = {}", app.model_space.hatch_dialog_mode),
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
                app.model_space.compare_tolerance = tolerance;
                Ok((format!("COMPARETOLERANCE = {tolerance}"), true))
            }
            _ => Err("SETVAR: a positive number required.".into()),
        },
        None => Ok((
            format!(
                "COMPARETOLERANCE = {}",
                app.model_space.compare_tolerance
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
                    app.model_space.selection_window_color = color;
                    app.sync_model_space_theme(false);
                    Ok((format!("WINDOWSAREACOLOR = {color}"), true))
                }
                _ => Err("SETVAR: integer from 0 (Theme) to 255 required."
                    .into()),
            },
            None => Ok((
                format!(
                    "WINDOWSAREACOLOR = {}",
                    app.model_space.selection_window_color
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
                    app.model_space.selection_crossing_color = color;
                    app.sync_model_space_theme(false);
                    Ok((format!("CROSSINGAREACOLOR = {color}"), true))
                }
                _ => Err("SETVAR: integer from 0 (Theme) to 255 required."
                    .into()),
            },
            None => Ok((
                format!(
                    "CROSSINGAREACOLOR = {}",
                    app.model_space.selection_crossing_color
                ),
                false,
            )),
        }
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
                app.model_space.selection_preview = mode;
                Ok((format!("SELECTIONPREVIEW = {mode}"), true))
            }
            _ => Err("SETVAR: integer from 0 to 3 required.".into()),
        },
        None => Ok((
            format!(
                "SELECTIONPREVIEW = {}",
                app.model_space.selection_preview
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
                app.model_space.selection_preview_limit = limit;
                Ok((format!("SELECTIONPREVIEWLIMIT = {limit}"), true))
            }
            _ => Err("SETVAR: non-negative integer required.".into()),
        },
        None => Ok((
            format!("SELECTIONPREVIEWLIMIT = {}", app.model_space.selection_preview_limit),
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
                app.model_space.grip_size = size;
                app.sync_model_space_theme(false);
                Ok((format!("GRIPSIZE = {size}"), true))
            }
            _ => Err("SETVAR: integer from 1 to 25 required.".into()),
        },
        None => Ok((
            format!("GRIPSIZE = {}", app.model_space.grip_size),
            false,
        )),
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
                app.grip_object_limit = limit;
                Ok((format!("GRIPOBJLIMIT = {limit}"), true))
            }
            _ => Err(
                "SETVAR: integer from 0 to 32767 required (0 = no limit)."
                    .into(),
            ),
        },
        None => Ok((
            format!("GRIPOBJLIMIT = {}", app.grip_object_limit),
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
                    app.model_space.grip_color = color;
                    app.sync_model_space_theme(false);
                    Ok((format!("GRIPCOLOR = {color}"), true))
                }
                _ => Err("SETVAR: integer from 0 (Theme) to 255 required."
                    .into()),
            },
            None => Ok((
                format!("GRIPCOLOR = {}", app.model_space.grip_color),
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
                    app.model_space.grip_hot = color;
                    app.sync_model_space_theme(false);
                    Ok((format!("GRIPHOT = {color}"), true))
                }
                _ => Err("SETVAR: integer from 0 (Theme) to 255 required."
                    .into()),
            }
        }
        None => {
            Ok((format!("GRIPHOT = {}", app.model_space.grip_hot), false))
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
                    app.model_space.grip_hover = color;
                    app.sync_model_space_theme(false);
                    Ok((format!("GRIPHOVER = {color}"), true))
                }
                _ => Err("SETVAR: integer from 0 (Theme) to 255 required."
                    .into()),
            },
            None => Ok((
                format!("GRIPHOVER = {}", app.model_space.grip_hover),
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
                app.snap_angle_deg = angle.rem_euclid(360.0);
                Ok((format!("SNAPANG = {}", app.snap_angle_deg), true))
            }
            _ => Err("SETVAR: finite numeric value required.".into()),
        },
        None => Ok((format!("SNAPANG = {}", app.snap_angle_deg), false)),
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
                app.cliprompt_lines = n;
                app.command_line.set_cliprompt_lines(n as u8);
                Ok((format!("CLIPROMPTLINES = {n}"), true))
            }
            _ => Err("SETVAR: integer from 0 to 50 required.".into()),
        },
        None => Ok((
            format!("CLIPROMPTLINES = {}", app.cliprompt_lines),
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
                app.navvcube_opacity = n;
                for tab in &app.tabs {
                    tab.scene.viewcube_opacity.set(f32::from(n) / 100.0);
                }
                Ok((format!("NAVVCUBEOPACITY = {n}"), true))
            }
            _ => Err("SETVAR: integer from 0 to 100 required.".into()),
        },
        None => Ok((
            format!("NAVVCUBEOPACITY = {}", app.navvcube_opacity),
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
                app.commandline_fade_ms = n;
                app.command_line.set_commandline_fade_ms(n as u32);
                Ok((format!("COMMANDLINEFADETIME = {n}"), true))
            }
            _ => Err("SETVAR: integer from 0 to 60000 required.".into()),
        },
        None => Ok((
            format!("COMMANDLINEFADETIME = {}", app.commandline_fade_ms),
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
