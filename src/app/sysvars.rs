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
    pub run: fn(&mut OpenCADStudio, usize, &str, &Option<String>) -> Outcome,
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

mod interface;
use interface::*;

mod selection;
use selection::*;

mod drawing;
pub(crate) use drawing::*;

/// A handler: the tab, the variable's name, the value typed and the whole
/// command line. `None` leaves the variable to the other tables.
type CommandRun = fn(&mut OpenCADStudio, usize, &str, &Option<String>, &str) -> Option<Task<Message>>;

/// Variables with a handler of their own: a function that answers SETVAR
/// for them and ends the command (`None` sends SETVAR on to its other
/// cases).
pub(crate) struct CommandVar {
    pub names: &'static [&'static str],
    pub run: CommandRun,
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
    name: &str,
    value: &Option<String>,
    _cmd: &str,
) -> Option<Task<Message>> {
    Some(app.annotation_setvar(i, name, value.as_deref()))
}

/// GROUPDISPLAYMODE.
fn setvar_groupdisplaymode(
    app: &mut OpenCADStudio,
    _i: usize,
    _name: &str,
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
    name: &str,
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
    _name: &str,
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
    _name: &str,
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
    _name: &str,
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
    _name: &str,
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
    _name: &str,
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
    name: &str,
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
                app.pending.pending_setvar = Some(name.to_string());
            }
        }
    } else {
        app.command_line.push_output(
            &crate::ui::command_line::value_prompt(name, &current),
        );
        app.pending.pending_setvar = Some(name.to_string());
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
    name: &str,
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
        app.pending.pending_setvar = Some(name.to_string());
    }
    Some(app.finish_dispatch(cmd))
}

/// CETRANSPARENCY.
fn setvar_cetransparency(
    app: &mut OpenCADStudio,
    i: usize,
    name: &str,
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
        app.pending.pending_setvar = Some(name.to_string());
    }
    Some(app.finish_dispatch(cmd))
}

/// Snapping to the geometry inside underlays (one switch for
/// PDF underlays and underlays in general).
/// The PDF Import Settings' options as bits.
fn setvar_pdfimportmode(
    app: &mut OpenCADStudio,
    _i: usize,
    name: &str,
    value: &Option<String>,
    cmd: &str,
) -> Option<Task<Message>> {
    use crate::modules::insert::pdf_import::{
        import_settings, set_import_settings, ImportLayers,
    };
    let mut settings = import_settings();
    let (current, max) = match name {
        "PDFIMPORTMODE" => (settings.mode(), 31),
        "PDFIMPORTFILTER" => (settings.filter(), 15),
        _ => (settings.layers_value(), 2),
    };
    if let Some(value) = &value {
        match value.parse::<i16>().ok().filter(|v| (0..=max).contains(v)) {
            Some(v) => {
                match name {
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
        app.pending.pending_setvar = Some(name.to_string());
    }
    Some(app.finish_dispatch(cmd))
}

/// A folder name; "." clears it.
fn setvar_pdfimportimagepath(
    app: &mut OpenCADStudio,
    _i: usize,
    name: &str,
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
            app.pending.pending_setvar = Some(name.to_string());
        }
    }
    Some(app.finish_dispatch(cmd))
}

/// PDFSHXTEXT's profile switches, taken as 1 / 0 or ON / OFF;
/// PDFSHXTEXTSETTINGS shows its value as a number.
fn setvar_pdfshxlayer(
    app: &mut OpenCADStudio,
    _i: usize,
    name: &str,
    value: &Option<String>,
    cmd: &str,
) -> Option<Task<Message>> {
    use crate::modules::insert::pdf_shx_text::{set_settings, settings};
    let mut s = settings();
    let on = match name {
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
                match name {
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

/// UCSORTHO / UCSVIEW.
fn setvar_ucsortho(
    app: &mut OpenCADStudio,
    _i: usize,
    name: &str,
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

/// DGNIMPORTMODE.
fn setvar_dgnimportmode(
    app: &mut OpenCADStudio,
    _i: usize,
    name: &str,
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
            app.pending.pending_setvar = Some(name.to_string());
        }
        None => {
            app.command_line.push_output(
                &crate::ui::command_line::value_prompt(
                    "DGNIMPORTMODE",
                    &current,
                ),
            );
            app.pending.pending_setvar = Some(name.to_string());
        }
    }
    Some(app.finish_dispatch(cmd))
}

/// SURFACEASSOCIATIVITY.
fn setvar_surfaceassociativity(
    app: &mut OpenCADStudio,
    _i: usize,
    name: &str,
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
            app.pending.pending_setvar = Some(name.to_string());
        }
        None => {
            app.command_line.push_output(
                &crate::ui::command_line::value_prompt(
                    "SURFACEASSOCIATIVITY",
                    &current,
                ),
            );
            app.pending.pending_setvar = Some(name.to_string());
        }
    }
    Some(app.finish_dispatch(cmd))
}

/// FIELDDISPLAY.
fn setvar_fielddisplay(
    app: &mut OpenCADStudio,
    _i: usize,
    name: &str,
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
            app.pending.pending_setvar = Some(name.to_string());
        }
        None => {
            app.command_line.push_output(
                &crate::ui::command_line::value_prompt(
                    "FIELDDISPLAY",
                    &current,
                ),
            );
            app.pending.pending_setvar = Some(name.to_string());
        }
    }
    Some(app.finish_dispatch(cmd))
}

/// TRIMEXTENDMODE.
fn setvar_trimextendmode(
    app: &mut OpenCADStudio,
    _i: usize,
    name: &str,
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
            app.pending.pending_setvar = Some(name.to_string());
        }
        None => {
            app.command_line.push_output(&prompt);
            app.pending.pending_setvar = Some(name.to_string());
        }
    }
    Some(app.finish_dispatch(cmd))
}

/// UCSDETECT.
fn setvar_ucsdetect(
    app: &mut OpenCADStudio,
    _i: usize,
    name: &str,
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
            app.pending.pending_setvar = Some(name.to_string());
        }
        None => {
            app.command_line.push_output(&prompt);
            app.pending.pending_setvar = Some(name.to_string());
        }
    }
    Some(app.finish_dispatch(cmd))
}

/// SELECTSIMILARMODE.
fn setvar_selectsimilarmode(
    app: &mut OpenCADStudio,
    _i: usize,
    name: &str,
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
            app.pending.pending_setvar = Some(name.to_string());
        }
        None => {
            app.command_line.push_output(&prompt);
            app.pending.pending_setvar = Some(name.to_string());
        }
    }
    Some(app.finish_dispatch(cmd))
}

/// OSNAPZ.
fn setvar_osnapz(
    app: &mut OpenCADStudio,
    _i: usize,
    name: &str,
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
            app.pending.pending_setvar = Some(name.to_string());
        }
        None => {
            app.command_line.push_output(&prompt);
            app.pending.pending_setvar = Some(name.to_string());
        }
    }
    Some(app.finish_dispatch(cmd))
}

/// PROJMODE: 0 and 1 the current UCS, 2 the view (TRIM, EXTEND).
fn setvar_projmode(
    app: &mut OpenCADStudio,
    _i: usize,
    name: &str,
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
            app.pending.pending_setvar = Some(name.to_string());
        }
        None => {
            app.command_line.push_output(&prompt);
            app.pending.pending_setvar = Some(name.to_string());
        }
    }
    Some(app.finish_dispatch(cmd))
}

/// SELECTIONCYCLING.
fn setvar_selectioncycling(
    app: &mut OpenCADStudio,
    _i: usize,
    name: &str,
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
            app.pending.pending_setvar = Some(name.to_string());
        }
        None => {
            app.command_line.push_output(&prompt);
            app.pending.pending_setvar = Some(name.to_string());
        }
    }
    Some(app.finish_dispatch(cmd))
}

/// VPCONTROL.
fn setvar_vpcontrol(
    app: &mut OpenCADStudio,
    _i: usize,
    name: &str,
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
            app.pending.pending_setvar = Some(name.to_string());
        }
        None => {
            app.command_line.push_output(&prompt);
            app.pending.pending_setvar = Some(name.to_string());
        }
    }
    Some(app.finish_dispatch(cmd))
}

/// SDI 1: one drawing at a time (OPEN closes the current one).
fn setvar_sdi(
    app: &mut OpenCADStudio,
    _i: usize,
    name: &str,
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
            app.pending.pending_setvar = Some(name.to_string());
        }
        None => {
            app.command_line.push_output(&prompt);
            app.pending.pending_setvar = Some(name.to_string());
        }
    }
    Some(app.finish_dispatch(cmd))
}

/// FILEDIA.
fn setvar_filedia(
    app: &mut OpenCADStudio,
    _i: usize,
    name: &str,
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
            app.pending.pending_setvar = Some(name.to_string());
        }
        None => {
            app.command_line.push_output(
                &crate::ui::command_line::value_prompt("FILEDIA", &current),
            );
            app.pending.pending_setvar = Some(name.to_string());
        }
    }
    Some(app.finish_dispatch(cmd))
}

/// PDFOSNAP / DWFOSNAP / DGNOSNAP / UOSNAP.
fn setvar_pdfosnap(
    app: &mut OpenCADStudio,
    i: usize,
    name: &str,
    value: &Option<String>,
    cmd: &str,
) -> Option<Task<Message>> {
    use crate::scene::model::pdf_vector as pv;
    use document::entities::UnderlayType;
    // UOSNAP sets every kind and reads 2 while they differ.
    let kind = match name {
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
        app.pending.pending_setvar = Some(name.to_string());
    }
    Some(app.finish_dispatch(cmd))
}

/// SHOWHIST / SOLIDHIST.
fn setvar_showhist(
    app: &mut OpenCADStudio,
    i: usize,
    name: &str,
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
        app.pending.pending_setvar = Some(name.to_string());
    }
    Some(app.finish_dispatch(cmd))
}

/// DIMCONTINUEMODE.
fn setvar_dimcontinuemode(
    app: &mut OpenCADStudio,
    _i: usize,
    name: &str,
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
        app.pending.pending_setvar = Some(name.to_string());
    }
    Some(app.finish_dispatch(cmd))
}

/// The parametric constraint variables (CONSTRAINTSOLVEMODE, CONSTRAINTINFER,
/// the constraint bar and name format, DYNCONSTRAINTDISPLAY, CCONSTRAINTFORM).
fn setvar_constraintsolvemode(
    app: &mut OpenCADStudio,
    i: usize,
    name: &str,
    value: &Option<String>,
    cmd: &str,
) -> Option<Task<Message>> {
    let current = match name {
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
    let maximum = match name {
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
                match name {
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
        app.pending.pending_setvar = Some(name.to_string());
    }
    Some(app.finish_dispatch(cmd))
}

/// FILLETRAD, TRIMMODE, OFFSETDIST and the like.
fn setvar_command_default(
    app: &mut OpenCADStudio,
    _i: usize,
    name: &str,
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
    name: &str,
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
            app.pending.pending_setvar = Some(name.to_string());
        }
    }
    Some(app.finish_dispatch(cmd))
}

/// DONUTID / DONUTOD.
fn setvar_donutid(
    app: &mut OpenCADStudio,
    _i: usize,
    name: &str,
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
        app.pending.pending_setvar = Some(name.to_string());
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
