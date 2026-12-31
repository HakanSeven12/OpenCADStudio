//! The variables a drawing keeps: what new objects take, and how it shows them.

use super::*;

/// COMPARE's overlay colours: an index, a
/// colour name or R,G,B.
pub(super) fn setvar_comparecoloradded(
    app: &mut OpenCADStudio,
    _i: usize,
    name: &str,
    value: &Option<String>,
) -> Outcome {
    {
        let theme = &mut app.theme.model_space;
        let slot = match name {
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
pub(super) fn setvar_textfill(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &str,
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
pub(super) fn setvar_angbase(
    app: &mut OpenCADStudio,
    i: usize,
    _name: &str,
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
pub(super) fn setvar_splframe(
    app: &mut OpenCADStudio,
    i: usize,
    _name: &str,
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
pub(super) fn setvar_delobj(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &str,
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
pub(super) fn setvar_isolines(
    app: &mut OpenCADStudio,
    i: usize,
    _name: &str,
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
pub(super) fn setvar_attmode(
    app: &mut OpenCADStudio,
    i: usize,
    _name: &str,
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
pub(super) fn setvar_osmode(
    app: &mut OpenCADStudio,
    i: usize,
    _name: &str,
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
pub(super) fn setvar_surftype(
    app: &mut OpenCADStudio,
    i: usize,
    _name: &str,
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
pub(super) fn setvar_cmljust(
    app: &mut OpenCADStudio,
    i: usize,
    _name: &str,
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
pub(super) fn setvar_cmlscale(
    app: &mut OpenCADStudio,
    i: usize,
    _name: &str,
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
pub(super) fn setvar_cmlstyle(
    app: &mut OpenCADStudio,
    i: usize,
    _name: &str,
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
pub(super) fn setvar_sketchinc(
    app: &mut OpenCADStudio,
    i: usize,
    _name: &str,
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
pub(super) fn setvar_skpoly(
    app: &mut OpenCADStudio,
    i: usize,
    _name: &str,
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
pub(super) fn setvar_sktolerance(
    app: &mut OpenCADStudio,
    i: usize,
    _name: &str,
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
pub(super) fn setvar_clayer(
    app: &mut OpenCADStudio,
    i: usize,
    _name: &str,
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
pub(super) fn setvar_celtype(
    app: &mut OpenCADStudio,
    i: usize,
    _name: &str,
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
pub(super) fn setvar_textstyle(
    app: &mut OpenCADStudio,
    i: usize,
    _name: &str,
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
pub(super) fn setvar_frame(
    app: &mut OpenCADStudio,
    i: usize,
    name: &str,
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
                    app.pending.pending_setvar = Some(name.to_string());
                }
            },
            None => {
                app.command_line.push_output(
                    crate::tf!("Enter new value for {name} <{current}>:").as_ref(),
                );
                app.pending.pending_setvar = Some(name.to_string());
            }
        }
        Some(app.finish_dispatch(cmd))
    
}

/// The centre mark and centre line settings (CENTEREXE, CENTERLAYER, ...).
pub(super) fn setvar_center(
    app: &mut OpenCADStudio,
    i: usize,
    name: &str,
    value: &Option<String>,
    cmd: &str,
) -> Option<Task<Message>> {
    let task = app.center_setvar(name, value.as_deref(), i);
    let done = app.finish_dispatch(cmd);
    Some(Task::batch([task, done]))
}

/// The user registers USERI1-5, USERR1-5 and USERS1-5, kept with the drawing.
pub(super) fn setvar_user_register(
    app: &mut OpenCADStudio,
    i: usize,
    name: &str,
    value: &Option<String>,
    cmd: &str,
) -> Option<Task<Message>> {
    let value = value.clone();
    let (kind, slot) = user_register(name)?;
    app.user_register_setvar(i, kind, slot, value.as_deref());
    Some(app.finish_dispatch(cmd))
}

/// REVCLOUD's settings (arc length, variance, creation mode, grips).
pub(super) fn setvar_revcloud(
    app: &mut OpenCADStudio,
    i: usize,
    name: &str,
    value: &Option<String>,
    cmd: &str,
) -> Option<Task<Message>> {
    let value = value.clone();
    if !app.revcloud_setvar(name, value.as_deref(), i) {
        return None;
    }
    Some(app.finish_dispatch(cmd))
}

/// Point cloud settings, kept with the drawing.
pub(super) fn setvar_point_cloud(
    app: &mut OpenCADStudio,
    i: usize,
    name: &str,
    value: &Option<String>,
    cmd: &str,
) -> Option<Task<Message>> {
    let value = value.clone();
    let setting = crate::scene::model::point_cloud::setting(name)?;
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
                    &crate::ui::command_line::value_prompt(name, &current),
                );
                app.pending.pending_setvar = Some(name.to_string());
            }
        }
        None => {
            app.command_line.push_output(
                &crate::ui::command_line::value_prompt(name, &current),
            );
            app.pending.pending_setvar = Some(name.to_string());
        }
    }
    Some(app.finish_dispatch(cmd))
}

/// LAYOUTCREATEVIEWPORT and PICKLOCKED, switches of the application.
pub(super) fn setvar_layout_switches(
    app: &mut OpenCADStudio,
    _i: usize,
    name: &str,
    value: &Option<String>,
    cmd: &str,
) -> Option<Task<Message>> {
    let value = value.clone();
    if !(matches!(name, "LAYOUTCREATEVIEWPORT" | "PICKLOCKED")) {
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
                &crate::ui::command_line::value_prompt(name, &current),
            );
            app.pending.pending_setvar = Some(name.to_string());
        }
        None => {
            app.command_line.push_output(
                &crate::ui::command_line::value_prompt(name, &current),
            );
            app.pending.pending_setvar = Some(name.to_string());
        }
    }
    Some(app.finish_dispatch(cmd))
}

/// Switches kept with the drawing. XREFOVERRIDE 1 draws every object of an
/// xref with the properties of its layer, as if they were ByLayer;
/// GEOMARKERVISIBILITY 0 hides the marker of the geographic location.
pub(super) fn setvar_drawing_switch(
    app: &mut OpenCADStudio,
    i: usize,
    name: &str,
    value: &Option<String>,
    cmd: &str,
) -> Option<Task<Message>> {
    let document = &app.tabs[i].scene.session.document;
    let on = if name == "GEOMARKERVISIBILITY" {
        crate::scene::scene_markers::shows_geographic_marker(document)
    } else {
        crate::io::drawing_variable(document, name).is_some_and(|value| value.trim() == "1")
    };
    let current = if on { "1" } else { "0" };
    match value.as_deref().map(str::trim) {
        Some(new @ ("0" | "1")) => {
            if new != current {
                crate::io::set_drawing_variable(
                    &mut app.tabs[i].scene.session.document,
                    name,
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
                .push_output(&crate::ui::command_line::value_prompt(name, &current));
            app.pending.pending_setvar = Some(name.to_string());
        }
        None => {
            app.command_line
                .push_output(&crate::ui::command_line::value_prompt(name, &current));
            app.pending.pending_setvar = Some(name.to_string());
        }
    }
    Some(app.finish_dispatch(cmd))
}

/// TXT2MTXT's settings, kept in the user profile.
pub(super) fn setvar_txt2mtxt(
    app: &mut OpenCADStudio,
    _i: usize,
    name: &str,
    value: &Option<String>,
    cmd: &str,
) -> Option<Task<Message>> {
    let value = value.clone();
    let field = match name {
        "TXT2MTXTCOMBINEMTEXT" => 0,
        "TXT2MTXTTEXTORDER" => 1,
        "TXT2MTXTWORDWRAP" => 2,
        "TXT2MTXTLINESPACING" => 3,
        _ => return None,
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
                &crate::ui::command_line::value_prompt(name, &current),
            );
            app.pending.pending_setvar = Some(name.to_string());
        }
        None => {
            app.command_line.push_output(
                &crate::ui::command_line::value_prompt(name, &current),
            );
            app.pending.pending_setvar = Some(name.to_string());
        }
    }
    Some(app.finish_dispatch(cmd))
}

/// PELLIPSE: whether ELLIPSE draws a polyline, kept in the drawing.
pub(super) fn setvar_pellipse(
    app: &mut OpenCADStudio,
    i: usize,
    name: &str,
    value: &Option<String>,
    cmd: &str,
) -> Option<Task<Message>> {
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
            app.pending.pending_setvar = Some(name.to_string());
        }
        None => {
            app.command_line.push_output(&prompt);
            app.pending.pending_setvar = Some(name.to_string());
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
pub(super) fn bare(name: &str, value: &Option<String>) -> String {
    match value {
        Some(value) => format!("{name} {value}"),
        None => name.to_string(),
    }
}

/// The plot preferences and the current layout (`commands::plotvars`).
pub(super) fn setvar_plot(
    app: &mut OpenCADStudio,
    i: usize,
    name: &str,
    value: &Option<String>,
    _cmd: &str,
) -> Option<Task<Message>> {
    app.dispatch_plotvars(&bare(name, value), i)
}

/// The block variables (`commands::blockvars`).
pub(super) fn setvar_block(
    app: &mut OpenCADStudio,
    i: usize,
    name: &str,
    value: &Option<String>,
    _cmd: &str,
) -> Option<Task<Message>> {
    app.dispatch_blockvars(&bare(name, value), i)
}

/// The Block Editor's settings (`commands::block_editor_vars`). They are
/// answered before a running command ends, `SETVAR` form included, so this
/// row serves the listing and the lookups.
pub(super) fn setvar_block_editor(
    app: &mut OpenCADStudio,
    i: usize,
    name: &str,
    value: &Option<String>,
    _cmd: &str,
) -> Option<Task<Message>> {
    app.dispatch_block_editor_vars(&bare(name, value), i)
}

/// UCSFOLLOW, kept with the viewport (`commands::ucsfollow`).
pub(super) fn setvar_ucsfollow(
    app: &mut OpenCADStudio,
    i: usize,
    name: &str,
    value: &Option<String>,
    _cmd: &str,
) -> Option<Task<Message>> {
    app.dispatch_ucsfollow(&bare(name, value), i)
}

/// Variables that are commands as well: SETVAR hands them their value as the
/// command takes it (#5849).
pub(super) fn setvar_of_command(
    app: &mut OpenCADStudio,
    i: usize,
    name: &str,
    value: &Option<String>,
    _cmd: &str,
) -> Option<Task<Message>> {
    let Some(value) = value.as_deref().map(str::trim) else {
        let current = app.setting_text(i, name).unwrap_or_default();
        app.command_line
            .push_output(&crate::tf!("Enter new value for {name} <{current}>:"));
        app.pending.pending_setvar = Some(name.to_string());
        return Some(Task::none());
    };
    // Bit 1 shows the icon, bit 2 puts it at the origin.
    let steps: &[&str] = match (name, value) {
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
pub(super) fn setvar_view_grid(
    app: &mut OpenCADStudio,
    i: usize,
    name: &str,
    value: &Option<String>,
    _cmd: &str,
) -> Option<Task<Message>> {
    let value = value.as_deref();
    let current = match name {
        "PERSPECTIVE" => {
            let persp = app.tabs[i].scene.view_state.camera.borrow().projection
                == crate::scene::Projection::Perspective;
            (persp as i32).to_string()
        }
        "GRIDMODE" => (app.panels_shown.show_grid as i32).to_string(),
        "QPMODE" => app.quick_properties_mode().to_string(),
        "QPLOCATION" => (app.prefs.quick_properties_float as i32).to_string(),
        "SNAPMODE" | "SNAPTYPE" | "SNAPISOPAIR" | "POLARANG" | "POLARMODE" | "FACETRES" => {
            app.setting_text(i, name).unwrap_or_default()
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
        app.pending.pending_setvar = Some(name.to_string());
        return Some(Task::none());
    };
    match (name, value) {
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
pub(super) fn setvar_colorscheme(
    app: &mut OpenCADStudio,
    i: usize,
    name: &str,
    value: &Option<String>,
    _cmd: &str,
) -> Option<Task<Message>> {
    app.dispatch_families(&bare(name, value), i)
}
