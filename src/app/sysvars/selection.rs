//! The variables of selection, highlights, grips and the view cube.

use super::*;

/// SELECTIONAREA.
pub(super) fn setvar_selectionarea(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &str,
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
pub(super) fn setvar_selectionareaopacity(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &str,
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
pub(super) fn setvar_vphighlight(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &str,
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
pub(super) fn setvar_vphighlightopacity(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &str,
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
pub(super) fn setvar_selectioneffect(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &str,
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
pub(super) fn setvar_selectioneffectcolor(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &str,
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
pub(super) fn setvar_vsedgecolor(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &str,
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
pub(super) fn setvar_vsedgesmooth(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &str,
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
pub(super) fn setvar_vsoccludededges(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &str,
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
pub(super) fn setvar_hpdlgmode(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &str,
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
pub(super) fn setvar_comparetolerance(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &str,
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
pub(super) fn setvar_windowsareacolor(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &str,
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
pub(super) fn setvar_crossingareacolor(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &str,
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
pub(super) fn setvar_bindtype(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &str,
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
pub(super) fn setvar_previewfilter(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &str,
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
pub(super) fn setvar_selectionpreview(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &str,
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
pub(super) fn setvar_selectionpreviewlimit(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &str,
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
pub(super) fn setvar_gripsize(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &str,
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
inventory::submit!(crate::app::commands::AppTransparentFamily {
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
inventory::submit!(crate::app::commands::AppTransparentFamily {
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
pub(super) fn setvar_selectionmodes(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &str,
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
pub(super) fn setvar_gripobjlimit(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &str,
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
pub(super) fn setvar_gripcolor(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &str,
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
pub(super) fn setvar_griphot(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &str,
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
pub(super) fn setvar_griphover(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &str,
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
pub(super) fn setvar_snapang(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &str,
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
pub(super) fn setvar_clipromptlines(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &str,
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
pub(super) fn setvar_commandlineopacity(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &str,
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
pub(super) fn setvar_navvcubeopacity(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &str,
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
pub(super) fn setvar_navvcubeorient(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &str,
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
pub(super) fn setvar_commandlinefadetime(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &str,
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
