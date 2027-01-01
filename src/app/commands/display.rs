use super::*;
use crate::modules::civil::point_manual::Mode as PointManualMode;
use crate::ui::messages::FileImportMsg;
use crate::ui::messages::ModelExchangeMsg;
use crate::ui::messages::PanelsMsg;
use crate::ui::messages::StatusBarMsg;
use crate::ui::messages::{LandXmlData, LandXmlSurface};
use crate::ui::window::annotation_data::DataLinkMsg;
pub use crate::ui::window::annotation_data::{DataLinkCsv, DataLinkRead};
use crate::ui::window::drafting_settings::DraftingMsg;
use crate::ui::window::drawing_units::DrawingUnitsMsg;
use crate::ui::window::multiplot::MultiPlotMsg;
use crate::ui::window::plot::PlotMsg;
use crate::ui::window::print_all::PrintMsg;

mod annotation_scale;
mod civil;
mod data_link;
mod landxml;
mod output;
mod solids;
mod table_edit;

use annotation_scale::*;
use civil::*;
use data_link::*;
pub(crate) use data_link::{apply_link_rows, parse_csv_table};
use landxml::*;
pub(in crate::app) use landxml::landxml_data;
#[cfg(test)]
pub(super) use landxml::parse_landxml_surfaces;
use output::*;
use solids::*;
use table_edit::start_table_args;

// The system variables answered here, for HELP, the `VAR` badge and
// `SETVAR ?` (`modules::registry::VariableNames`).
inventory::submit!(crate::modules::registry::VariableNames(|| vec![
    "FILETAB",
    "LAYOUTTAB"
]));

impl OpenCADStudio {
    /// The ADJUST family's object prompt, keeping only the kinds `mode`
    /// takes (see `xadjust::keeps`).
    fn start_adjust_selection(&mut self, i: usize, name: &str, mode: &str) {
        use crate::command::CadCommand;
        use crate::modules::insert::xadjust;
        self.tabs[i].scene.session.deselect_all();
        self.refresh_properties();
        let command = crate::modules::draw::select::SelectObjectsCommand::filtered(
            name,
            &format!("_ADJUSTSEL {mode}"),
            xadjust::select_prompt(mode),
            xadjust::keeps(mode),
        );
        self.command_line.push_info(&command.prompt());
        self.command_line.set_step_options(command.options());
        self.tabs[i].active_cmd = Some(Box::new(command));
    }

    /// The Image Adjust dialog for the chosen images, starting from the
    /// first one's values; nothing opens without an image.
    fn open_image_adjust(&mut self, i: usize) {
        let keep = crate::modules::insert::xadjust::keeps("I");
        let scene = &self.tabs[i].scene;
        let images: Vec<(document::Handle, document::EntityType)> = scene
            .selected_entities()
            .into_iter()
            .filter(|(h, e)| keep(e) && !scene.is_layer_locked(*h))
            .map(|(h, e)| (h, e.clone()))
            .collect();
        let Some((_, document::EntityType::RasterImage(first))) = images.first() else {
            return;
        };
        let canvas = scene.view_state.bg_color;
        let state = crate::ui::window::pdf_dialogs::ImageAdjustState::new(
            images.iter().map(|(h, _)| *h).collect(),
            &first.file_path,
            [first.brightness, first.contrast, first.fade],
            [0, 1, 2].map(|k| (canvas[k].clamp(0.0, 1.0) * 255.0).round() as u8),
        );
        self.dialogs.image_adjust = Some(state);
        self.active_modal = Some(crate::app::ModalKind::ImageAdjust);
    }

    pub(in crate::app) fn update_image_adjust(
        &mut self,
        message: crate::ui::window::pdf_dialogs::PdfDialogMsg,
    ) -> Task<Message> {
        use crate::ui::window::pdf_dialogs::{PdfDialogMsg as M, IMAGE_ADJUST_DEFAULTS};
        let i = self.active_tab;
        let Some(state) = self.dialogs.image_adjust.as_mut() else {
            return Task::none();
        };
        match message {
            M::IaValue(row, value) => state.set(row as usize, value),
            M::IaStep(row, dir) => {
                let k = row as usize;
                state.set(k, state.values[k].saturating_add_signed(dir.signum()));
            }
            // A box takes whole numbers 0–100 only; anything else is not
            // typed in. An emptied box keeps the value until a number comes.
            M::IaText(row, typed) => {
                let k = row as usize;
                let typed = typed.trim().to_string();
                if typed.is_empty() {
                    state.texts[k] = typed;
                } else if let Some(value) = typed
                    .parse::<u8>()
                    .ok()
                    .filter(|v| *v <= 100 && typed.chars().all(|c| c.is_ascii_digit()))
                {
                    state.set(k, value);
                }
            }
            M::IaReset => state.set_all(IMAGE_ADJUST_DEFAULTS),
            M::IaApply => {
                let Some(state) = self.dialogs.image_adjust.take() else {
                    return Task::none();
                };
                self.close_active_modal();
                let [brightness, contrast, fade] = state.values;
                self.push_undo_snapshot(i, "IMAGEADJUST");
                let mut changed = Vec::new();
                for h in &state.handles {
                    if let Some(document::EntityType::RasterImage(img)) =
                        self.tabs[i].scene.session.document.get_entity_mut(*h)
                    {
                        img.brightness = brightness;
                        img.contrast = contrast;
                        img.fade = fade;
                        self.tabs[i].scene.reseed_derived_caches(*h);
                        changed.push((*h, crate::scene::ChangeKind::Modified));
                    }
                }
                if !changed.is_empty() {
                    self.tabs[i].scene.bump_entities(&changed);
                    self.tabs[i].dirty = true;
                }
                self.tabs[i].scene.session.deselect_all();
                self.refresh_properties();
            }
            _ => {}
        }
        Task::none()
    }
}

inventory::submit!(crate::command::CommandStart::new(&["UCSICON"], || {
    use crate::command::KeywordCommand;
    Box::new(KeywordCommand::new(
        "UCSICON",
        "UCSICON  [On / Off / NoOrigin / Origin]:",
        vec![
            ("On", "ON", None),
            ("Off", "OFF", None),
            ("NoOrigin", "NOORIGIN", None),
            ("Origin", "ORIGIN", None),
        ],
    ))
}));

inventory::submit!(crate::command::CommandStart::new(&["ANNOSCALE"], || {
    // Free text: a space belongs to the name of an architectural scale.
    use crate::command::FreeTextValuePromptCommand;
    Box::new(FreeTextValuePromptCommand::new(
        "ANNOSCALE",
        "ANNOSCALE  new annotation scale  (e.g. 1:50, 2:1, or a factor):",
    ))
}));

/// Interactive pan: left-drag pans the view until Esc. The only pan
/// path when there is no middle mouse button (trackpad / web).
fn start_pan(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    app.tabs[i].pan_mode = true;
    app.clear_navigation_hover(i);
    app.command_line.push_output(
        crate::t!("PAN: drag with the left mouse button. Press Esc to exit.").as_ref(),
    );
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["PAN"],
    start_pan
));

/// ── NAVVCUBE — toggle ViewCube visibility ────────────────────────────
fn start_navvcube(
    _app: &mut OpenCADStudio,
    _command_text: &str,
    _i: usize,
) -> Option<Task<Message>> {
    Some(Task::done(Message::Panels(PanelsMsg::ToggleViewCube)))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["NAVVCUBE"],
    start_navvcube
));

/// ── PROPERTIES — toggle Properties panel visibility ──────────────────
fn start_properties(
    _app: &mut OpenCADStudio,
    _command_text: &str,
    _i: usize,
) -> Option<Task<Message>> {
    Some(Task::done(Message::Panels(PanelsMsg::ToggleProperties)))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["PROPERTIES", "PROPS"],
    start_properties
));

/// ── GRAPHICATTRIBUTES — toggle Graphic Attributes palette ───────────
fn start_graphicattributes(
    _app: &mut OpenCADStudio,
    _command_text: &str,
    _i: usize,
) -> Option<Task<Message>> {
    Some(Task::done(Message::Panels(
        PanelsMsg::ToggleGraphicAttributes,
    )))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["GRAPHICATTRIBUTES"],
    start_graphicattributes
));

/// ── FILETAB — toggle file/document tabs ──────────────────────────────
fn start_filetab(
    _app: &mut OpenCADStudio,
    _command_text: &str,
    _i: usize,
) -> Option<Task<Message>> {
    Some(Task::done(Message::Panels(PanelsMsg::ToggleFileTabs)))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["FILETAB"],
    start_filetab
));

/// ── LAYOUTTAB — toggle layout/paper-space tabs ───────────────────────
fn start_layouttab(
    _app: &mut OpenCADStudio,
    _command_text: &str,
    _i: usize,
) -> Option<Task<Message>> {
    Some(Task::done(Message::Panels(PanelsMsg::ToggleLayoutTabs)))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["LAYOUTTAB"],
    start_layouttab
));

/// ── REDRAW / REGEN ──────────────────────────────────────────────
/// REDRAW — force a full re-rasterize of the current viewport next
/// frame, WITHOUT touching the DB (never bumps geometry_epoch /
/// block_epoch, never pushes undo). Scope: Active. This arm does not
/// itself clear previews or cancel commands (the normal non-transparent
/// dispatch teardown, commands/mod.rs:90-96, governs that separately);
/// it only queues a per-viewport cache invalidation.
fn start_redraw(app: &mut OpenCADStudio, _command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::scene::ViewportRefreshScope;
    app.tabs[i]
        .scene
        .request_refresh(ViewportRefreshScope::Active);
    app.command_line
        .push_output(crate::t!("REDRAW: viewport refreshed.").as_ref());
    Some(Task::none())
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["REDRAW"],
    start_redraw
));

/// REDRAWALL — force re-rasterize of every generated viewport.
fn start_redrawall(
    app: &mut OpenCADStudio,
    _command_text: &str,
    i: usize,
) -> Option<Task<Message>> {
    use crate::scene::ViewportRefreshScope;
    app.tabs[i].scene.request_refresh(ViewportRefreshScope::All);
    app.command_line
        .push_output(crate::t!("REDRAWALL: viewports refreshed.").as_ref());
    Some(Task::none())
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["REDRAWALL"],
    start_redrawall
));

/// Rebuild tessellation caches without modifying the document.
fn start_regen(app: &mut OpenCADStudio, _command_text: &str, i: usize) -> Option<Task<Message>> {
    // A regen is a field evaluation event (FIELDEVAL bit 16).
    app.tabs[i].scene.update_fields(16, None);
    app.tabs[i].scene.refresh_all_view_marks();
    app.tabs[i].scene.populate_hatches_from_document();
    app.tabs[i].scene.populate_meshes_from_document();
    // Temporary graphics do not survive it; an open Traverse Editor draws
    // its labels again (measured).
    app.tabs[i].scene.clear_temp_graphics();
    app.traverse_after_regen();
    app.command_line
        .push_output(crate::t!("REGEN: regenerated model.").as_ref());
    Some(Task::none())
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["REGEN", "REGENALL"],
    start_regen
));

/// ── Drafting aids — same toggles the status-bar pills drive, also
/// reachable by name from the command line. ─────────────────────────
/// GRID — show / hide the reference grid.
fn start_grid(_app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    Some(Task::done(Message::StatusBar(StatusBarMsg::ToggleGrid)))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["GRID"],
    start_grid
));

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "GRID ",
    start: start_drafting_aid_args,
});

/// SNAP — toggle cursor snapping to the grid.
fn start_snap(_app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    Some(Task::done(Message::StatusBar(StatusBarMsg::ToggleGridSnap)))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["SNAP"],
    start_snap
));

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "SNAP ",
    start: start_drafting_aid_args,
});

/// POLAR — toggle polar tracking.
fn start_polar(_app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    Some(Task::done(Message::StatusBar(StatusBarMsg::TogglePolar)))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["POLAR"],
    start_polar
));

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "POLAR ",
    start: start_drafting_aid_args,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "ORTHO ",
    start: start_drafting_aid_args,
});

/// `GRID ON`, `SNAP OFF`, `ORTHO ON`, `POLAR OFF`: the aid in the state the
/// word names. `GRID 10`, `SNAP 5` and `SNAP 5,10` set the spacing of the
/// active view as well and turn the aid on.
fn start_drafting_aid_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let (aid, value) = command_text.split_once(' ')?;
    let aid = aid.to_ascii_uppercase();
    let value = value.trim();
    let (is_on, toggle) = match aid.as_str() {
        "GRID" => (app.panels_shown.show_grid, StatusBarMsg::ToggleGrid),
        "SNAP" => (app.snapper.grid_snap(), StatusBarMsg::ToggleGridSnap),
        "POLAR" => (app.prefs.polar, StatusBarMsg::TogglePolar),
        _ => (app.drafting_settings.ortho_mode, StatusBarMsg::ToggleOrtho),
    };
    let spaced = matches!(aid.as_str(), "GRID" | "SNAP");
    let on = match value.to_ascii_uppercase().as_str() {
        "ON" => true,
        "OFF" => false,
        _ if spaced => {
            let mut parts = value
                .split(',')
                .map(crate::ui::window::drafting_settings::parse_snap_spacing);
            let x = parts.next().flatten();
            let y = parts.next().unwrap_or(x);
            let (Some(x), Some(y), None) = (x, y, parts.next()) else {
                app.command_line
                    .push_error(&format!("Usage: {aid} [ON|OFF|<spacing>|<x>,<y>]"));
                return Some(app.finish_dispatch(command_text));
            };
            let mut spacing = app.tabs[i].scene.active_view_spacing();
            if aid == "GRID" {
                spacing.grid = [x, y];
            } else {
                spacing.snap = [x, y];
            }
            app.set_view_spacing(i, spacing);
            true
        }
        _ => {
            app.command_line
                .push_error(&format!("Usage: {aid} [ON|OFF]"));
            return Some(app.finish_dispatch(command_text));
        }
    };
    if on != is_on {
        // At once, so the next command on the line works with it.
        return Some(app.update(Message::StatusBar(toggle)));
    }
    Some(app.finish_dispatch(command_text))
}

/// CELTYPE <name> — the current linetype, as LINETYPE SET.
fn start_celtype_args(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let (_, name) = command_text.split_once(' ')?;
    app.try_dispatch_command(
        &format!("LINETYPE SET {}", name.trim()),
        super::CommandSource::Program,
    )
}

/// CELTYPE on its own reports it, as SETVAR does.
fn start_celtype(app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.try_dispatch_command("SETVAR CELTYPE", super::CommandSource::Program)
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["CELTYPE"],
    start_celtype
));

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "CELTYPE ",
    start: start_celtype_args,
});

/// DSETTINGS / OSNAP — open the drafting-settings popup, which is OCS's
/// settings surface (the persisted DYN/ORTHO/POLAR/OSNAP prefs).
fn start_dsettings(
    _app: &mut OpenCADStudio,
    _command_text: &str,
    _i: usize,
) -> Option<Task<Message>> {
    Some(Task::done(Message::StatusBar(
        StatusBarMsg::ToggleSnapPopup,
    )))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["DSETTINGS", "DRAFTINGSETTINGS"],
    start_dsettings
));

/// OSNAP opens it on the Object Snap tab.
fn start_osnap(_app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    Some(
        Task::done(Message::StatusBar(StatusBarMsg::ToggleSnapPopup)).chain(Task::done(
            Message::Drafting(DraftingMsg::SettingsTabChanged(
                crate::ui::window::drafting_settings::DraftingSettingsTab::ObjectSnap,
            )),
        )),
    )
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["OSNAP"],
    start_osnap
));

/// SNAPMENU opens the menu of object snaps for the next point at the cursor.
fn start_snapmenu(
    app: &mut OpenCADStudio,
    _command_text: &str,
    _i: usize,
) -> Option<Task<Message>> {
    Some(app.run_action("SNAPMENU"))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["SNAPMENU"],
    start_snapmenu
));

/// UNITS — length and angle formats, plus the insertion unit. The
/// status-bar button covers the length format alone; everything else
/// about how this drawing writes numbers is here.
fn start_units(_app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    Some(Task::done(Message::DrawingUnits(
        DrawingUnitsMsg::OpenDrawingUnits,
    )))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["UNITS", "DDUNITS"],
    start_units
));

/// ── INTERFACESETTINGS — the Interface Settings popover ──────────────
fn start_interfacesettings(
    app: &mut OpenCADStudio,
    _command_text: &str,
    _i: usize,
) -> Option<Task<Message>> {
    Some(app.on_interface(crate::ui::interface_settings::InterfaceMsg::Open))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["INTERFACESETTINGS"],
    start_interfacesettings
));

/// ── QUICKPROPERTIES — toggle the floating quick-properties readout ───
fn start_quickproperties(
    _app: &mut OpenCADStudio,
    _command_text: &str,
    _i: usize,
) -> Option<Task<Message>> {
    Some(Task::done(Message::StatusBar(
        StatusBarMsg::ToggleQuickProperties,
    )))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["QUICKPROPERTIES"],
    start_quickproperties
));

fn start_bparameters(
    app: &mut OpenCADStudio,
    command_text: &str,
    _i: usize,
) -> Option<Task<Message>> {
    let cmd = command_text;
    let id = crate::ui::dock::PanelId::ParametersManager;
    let open = cmd == "BPARAMETERS" && !app.dock_panel_visible(id);
    Some(app.dock_set_open(id, open))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["BPARAMETERS", "BPARAMETERSCLOSE"],
    start_bparameters
));

fn start_bauthorpalette(
    app: &mut OpenCADStudio,
    command_text: &str,
    _i: usize,
) -> Option<Task<Message>> {
    let cmd = command_text;
    let id = crate::ui::dock::PanelId::AuthoringPalettes;
    let open = cmd == "BAUTHORPALETTE" && !app.dock_panel_visible(id);
    Some(app.dock_set_open(id, open))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["BAUTHORPALETTE", "BAUTHORPALETTECLOSE"],
    start_bauthorpalette
));

/// ── TOOLPALETTES / TOOLPALETTESCLOSE — dockable Tool Palettes panel ──
fn start_toolpalettes(
    app: &mut OpenCADStudio,
    command_text: &str,
    _i: usize,
) -> Option<Task<Message>> {
    let cmd = command_text;
    let open = cmd == "TOOLPALETTES";
    Some(app.set_tool_palettes_open(open))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["TOOLPALETTES", "TOOLPALETTESCLOSE"],
    start_toolpalettes
));

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["EXTRUDE"],
    start_extrude
));

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["THICKEN"],
    start_thicken
));

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["PRESSPULL"],
    start_presspull
));

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["REVOLVE"],
    start_revolve
));

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["SWEEP"],
    start_sweep
));

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["LOFT"],
    start_loft
));

/// ── OBJ import ───────────────────────────────────────────────
fn start_importobj(
    _app: &mut OpenCADStudio,
    _command_text: &str,
    _i: usize,
) -> Option<Task<Message>> {
    Some(Task::done(Message::ModelExchange(
        ModelExchangeMsg::ObjImport,
    )))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["IMPORTOBJ", "OBJIMPORT"],
    start_importobj
));

/// ── STL export ────────────────────────────────────────────────
fn start_stlout(_app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    Some(Task::done(Message::ModelExchange(
        ModelExchangeMsg::StlExport,
    )))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["STLOUT", "EXPORTSTL"],
    start_stlout
));

/// STLOUT with the file named after it (a script or the automation
/// server): exports there without a dialog.
fn start_stlout_file(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let rest = command_text.split_once(' ').map_or("", |(_, rest)| rest.trim().trim_matches('"'));
    if rest.is_empty() {
        return start_stlout(app, command_text, i);
    }
    if app.tabs[i].scene.models.meshes.is_empty() {
        app.command_line.push_error(crate::t!("STLOUT: no 3D mesh data in this drawing.").as_ref());
        return Some(Task::none());
    }
    let mut path = std::path::PathBuf::from(rest);
    if path.extension().is_none() {
        path.set_extension("stl");
    }
    Some(Task::done(Message::ModelExchange(ModelExchangeMsg::StlExportPath(Some(path)))))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "STLOUT ",
    start: start_stlout_file,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "EXPORTSTL ",
    start: start_stlout_file,
});

/// FBXEXPORT — export 3D meshes to FBX for visualisation tools. The file
/// comes from the save dialog, or with FILEDIA 0 from the command line.
fn start_fbxexport(
    app: &mut OpenCADStudio,
    _command_text: &str,
    i: usize,
) -> Option<Task<Message>> {
    if crate::sys::file_dia() {
        return Some(Task::done(Message::ModelExchange(
            ModelExchangeMsg::FbxExport,
        )));
    }
    let command =
        crate::command::FreeTextValuePromptCommand::new("FBXEXPORT", "Enter FBX file name:");
    app.command_line.push_info(&command.prompt());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(Task::none())
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["FBXEXPORT", "EXPORTFBX"],
    start_fbxexport
));

/// FBXEXPORT with the file named after it (a script, the automation
/// server, or the FILEDIA 0 prompt): exports there without a dialog.
fn start_fbxexport_file(
    app: &mut OpenCADStudio,
    command_text: &str,
    i: usize,
) -> Option<Task<Message>> {
    let rest = command_text
        .split_once(' ')
        .map_or("", |(_, rest)| rest.trim().trim_matches('"'));
    if rest.is_empty() {
        return Some(Task::none());
    }
    if app.tabs[i].scene.models.meshes.is_empty() {
        app.command_line
            .push_error(crate::t!("FBXEXPORT: no 3D mesh data in this drawing.").as_ref());
        return Some(Task::none());
    }
    let mut path = std::path::PathBuf::from(rest);
    if path.extension().is_none() {
        path.set_extension("fbx");
    }
    Some(Task::done(Message::ModelExchange(
        ModelExchangeMsg::FbxExportPath(Some(path)),
    )))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "FBXEXPORT ",
    start: start_fbxexport_file,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "EXPORTFBX ",
    start: start_fbxexport_file,
});

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["PLOTSTYLEPANEL", "PLOTSTYLEEDITOR", "STYLESMANAGER"],
    start_plotstylepanel
));

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["PLOT", "PRINT"],
    start_plot
));

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["PNGOUT", "JPGOUT", "BMPOUT", "TIFOUT", "SVGOUT", "WMFOUT"],
    start_pngout
));

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["EXPORTSVG"],
    start_exportsvg
));

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["PAGESETUP"],
    start_pagesetup
));

/// IMAGEADJUST: chosen images (pickfirst first), then the dialog.
fn start_imageadjust(
    app: &mut OpenCADStudio,
    command_text: &str,
    i: usize,
) -> Option<Task<Message>> {
    let keep = crate::modules::insert::xadjust::keeps("I");
    let chosen: Vec<document::Handle> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .filter(|(_, e)| keep(e))
        .map(|(h, _)| h)
        .collect();
    if chosen.is_empty() {
        app.tabs[i].scene.session.deselect_all();
        app.refresh_properties();
        let command = crate::modules::draw::select::SelectObjectsCommand::filtered(
            "IMAGEADJUST",
            "_IMAGEADJUSTSEL",
            crate::modules::insert::xadjust::select_prompt("I"),
            keep,
        );
        use crate::command::CadCommand;
        app.command_line.push_info(&command.prompt());
        app.command_line.set_step_options(command.options());
        app.tabs[i].active_cmd = Some(Box::new(command));
    } else {
        app.tabs[i]
            .scene
            .replace_selection(chosen.into_iter().collect());
        return Some(app.dispatch_command("_IMAGEADJUSTSEL"));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["IMAGEADJUST"],
    start_imageadjust
));

fn start_imageadjustsel(
    app: &mut OpenCADStudio,
    _command_text: &str,
    i: usize,
) -> Option<Task<Message>> {
    app.open_image_adjust(i);
    Some(app.finish_dispatch("IMAGEADJUST"))
}

inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["_IMAGEADJUSTSEL"],
    start_imageadjustsel
));

/// ── UCSICON — toggle UCS icon visibility on all viewports ────────────
/// UCSICON ON       — show UCS icon in all viewports
/// UCSICON OFF      — hide UCS icon in all viewports
/// UCSICON NOORIGIN — show icon but not at origin (show at corner)
/// UCSICON ORIGIN   — show icon at UCS origin
fn start_ucsicon_args(
    app: &mut OpenCADStudio,
    command_text: &str,
    i: usize,
) -> Option<Task<Message>> {
    let cmd = command_text;
    let sub = cmd.split_whitespace().nth(1).unwrap_or("").to_uppercase();
    match sub.as_str() {
        "ON" | "OFF" | "NOORIGIN" | "ORIGIN" => {
            app.push_undo_snapshot(i, "UCSICON");
            let visible = sub != "OFF";
            let at_origin = sub == "ORIGIN";
            // Update model-space icon flags.
            app.prefs.show_ucs_icon = visible;
            app.ribbon.set_ucs_icon(visible);
            if sub == "NOORIGIN" || sub == "ORIGIN" {
                app.prefs.ucs_icon_at_origin = at_origin;
            }
            app.tabs[i]
                .scene
                .session
                .set_active_vport_ucs_icon(app.prefs.show_ucs_icon, app.prefs.ucs_icon_at_origin);
            let mut count = 0usize;
            for entity in app.tabs[i].scene.session.document.entities_mut() {
                if let document::EntityType::Viewport(vp) = entity {
                    vp.status.ucs_icon_visible = visible;
                    if sub == "NOORIGIN" || sub == "ORIGIN" {
                        vp.status.ucs_icon_at_origin = at_origin;
                    }
                    count += 1;
                }
            }
            app.tabs[i].dirty = true;
            app.command_line.push_output(
                crate::tf!("UCSICON {sub}: updated {count} viewport(s) + model space.").as_ref(),
            );
        }
        "" | "TOGGLE" => {
            // Bare UCSICON toggles visibility; the ribbon button
            // sends TOGGLE instead of opening the prompt.
            app.push_undo_snapshot(i, "UCSICON");
            let visible = !app.prefs.show_ucs_icon;
            app.prefs.show_ucs_icon = visible;
            app.ribbon.set_ucs_icon(visible);
            app.tabs[i]
                .scene
                .session
                .set_active_vport_ucs_icon(visible, app.prefs.ucs_icon_at_origin);
            for entity in app.tabs[i].scene.session.document.entities_mut() {
                if let document::EntityType::Viewport(vp) = entity {
                    vp.status.ucs_icon_visible = visible;
                }
            }
            app.tabs[i].dirty = true;
            let state = if visible { "ON" } else { "OFF" };
            app.command_line
                .push_output(crate::tf!("UCSICON {state}").as_ref());
        }
        _ => {
            app.command_line.push_error(
                crate::t!("Usage: UCSICON ON | OFF | NOORIGIN | ORIGIN").as_ref(),
            );
        }
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "UCSICON ",
    start: start_ucsicon_args,
});

fn start_limits_set_args(
    app: &mut OpenCADStudio,
    command_text: &str,
    i: usize,
) -> Option<Task<Message>> {
    let cmd = command_text;
    let tokens: Vec<&str> = cmd["LIMITS SET ".len()..].split_whitespace().collect();
    let values: Result<Vec<f64>, _> = tokens.iter().map(|value| value.parse()).collect();
    let Ok(values) = values else {
        app.command_line
            .push_error(crate::t!("LIMITS: four numeric coordinates required.").as_ref());
        return Some(Task::none());
    };
    if tokens.len() != 4 || !values.iter().all(|value| value.is_finite()) {
        app.command_line
            .push_error(crate::t!("LIMITS: four finite numeric coordinates required.").as_ref());
    } else {
        let first = glam::DVec2::new(values[0], values[1]);
        let opposite = glam::DVec2::new(values[2], values[3]);
        let min = first.min(opposite);
        let max = first.max(opposite);
        if min.x == max.x || min.y == max.y {
            app.command_line
                .push_error(crate::t!("LIMITS: corners must define a non-zero area.").as_ref());
        } else {
            app.push_undo_snapshot(i, "LIMITS");
            app.tabs[i].scene.set_current_drawing_limits(min, max);
            app.tabs[i].dirty = true;
            app.command_line.push_output(
                crate::tf!(
                    "Drawing limits: {:.4},{:.4} to {:.4},{:.4}.",
                    min.x,
                    min.y,
                    max.x,
                    max.y
                )
                .as_ref(),
            );
        }
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "LIMITS SET ",
    start: start_limits_set_args,
});

fn start_isoplane_args(
    app: &mut OpenCADStudio,
    command_text: &str,
    _i: usize,
) -> Option<Task<Message>> {
    let cmd = command_text;
    let plane = match cmd.trim_start_matches("ISOPLANE").trim() {
        "LEFT" | "L" => Some(crate::app::settings::IsoPlane::Left),
        "TOP" | "T" => Some(crate::app::settings::IsoPlane::Top),
        "RIGHT" | "R" => Some(crate::app::settings::IsoPlane::Right),
        _ => None,
    };
    if let Some(plane) = plane {
        return Some(Task::done(Message::StatusBar(StatusBarMsg::SetIsoPlane(
            plane,
        ))));
    }
    app.command_line
        .push_error(crate::t!("ISOPLANE: expected Left, Top, or Right.").as_ref());
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "ISOPLANE ",
    start: start_isoplane_args,
});

fn start_isodraft_args(
    app: &mut OpenCADStudio,
    command_text: &str,
    _i: usize,
) -> Option<Task<Message>> {
    let cmd = command_text;
    let requested = match cmd.trim_start_matches("ISODRAFT").trim() {
        "1" | "ON" => Some(true),
        "0" | "OFF" => Some(false),
        _ => None,
    };
    match requested {
        Some(value) if value != app.prefs.isometric_drafting => {
            return Some(Task::done(Message::StatusBar(
                StatusBarMsg::ToggleIsometricDrafting,
            )));
        }
        Some(_) => {}
        None => app
            .command_line
            .push_error(crate::t!("ISODRAFT: expected On or Off.").as_ref()),
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "ISODRAFT ",
    start: start_isodraft_args,
});

fn start_xdata_args(
    app: &mut OpenCADStudio,
    command_text: &str,
    i: usize,
) -> Option<Task<Message>> {
    let cmd = command_text;
    use document::xdata::{ExtendedDataRecord, XDataValue};
    let rest = cmd.trim_start_matches("XDATA").trim();
    let parts: Vec<&str> = rest.splitn(3, char::is_whitespace).collect();
    let sub = parts.first().map(|s| s.to_uppercase()).unwrap_or_default();
    let selected_handles: Vec<document::Handle> = app.tabs[i]
        .scene
        .selected_entities()
        .iter()
        .map(|(h, _)| *h)
        .collect();
    if selected_handles.is_empty() {
        app.command_line
            .push_error(crate::t!("XDATA: select entities first.").as_ref());
    } else {
        match sub.as_str() {
            "LIST" | "" => {
                for sh in &selected_handles {
                    if let Some(entity) = app.tabs[i].scene.session.document.get_entity(*sh) {
                        let xd = &entity.common().extended_data;
                        if xd.is_empty() {
                            app.command_line
                                .push_output(crate::tf!("  {:x}: no xdata.", sh.value()).as_ref());
                        } else {
                            for rec in xd.records() {
                                app.command_line.push_output(
                                    crate::tf!(
                                        "  {:x} [{}]: {} value(s)",
                                        sh.value(),
                                        rec.application_name,
                                        rec.values.len()
                                    )
                                    .as_ref(),
                                );
                                for v in &rec.values {
                                    app.command_line
                                        .push_output(crate::tf!("    {:?}", v).as_ref());
                                }
                            }
                        }
                    }
                }
            }
            "SET" => {
                let app_name = parts.get(1).copied().unwrap_or("OpenCADStudio");
                let val = parts.get(2).copied().unwrap_or("");
                let editable: Vec<_> = selected_handles
                    .iter()
                    .copied()
                    .filter(|handle| !app.tabs[i].scene.is_layer_locked(*handle))
                    .collect();
                if editable.is_empty() {
                    app.command_line.push_error(
                        crate::t!("XDATA: selected entities are on locked layers.").as_ref(),
                    );
                    return Some(Task::none());
                }
                app.push_undo_snapshot(i, "XDATA SET");
                for sh in &editable {
                    if let Some(entity) = app.tabs[i].scene.session.document.get_entity_mut(*sh) {
                        let mut rec = ExtendedDataRecord::new(app_name);
                        rec.add_value(XDataValue::String(val.to_string()));
                        entity.common_mut().extended_data.add_record(rec);
                    }
                }
                app.tabs[i].dirty = true;
                app.command_line.push_output(
                    crate::tf!(
                        "XDATA: set [{app_name}] = \"{val}\" on {} entity/entities.",
                        editable.len()
                    )
                    .as_ref(),
                );
            }
            "CLEAR" => {
                let app_filter = parts.get(1).copied();
                let editable: Vec<_> = selected_handles
                    .iter()
                    .copied()
                    .filter(|handle| !app.tabs[i].scene.is_layer_locked(*handle))
                    .collect();
                if editable.is_empty() {
                    app.command_line.push_error(
                        crate::t!("XDATA: selected entities are on locked layers.").as_ref(),
                    );
                    return Some(Task::none());
                }
                app.push_undo_snapshot(i, "XDATA CLEAR");
                for sh in &editable {
                    if let Some(entity) = app.tabs[i].scene.session.document.get_entity_mut(*sh) {
                        let xd = &mut entity.common_mut().extended_data;
                        if let Some(app_name) = app_filter {
                            // Rebuild without the matching app_name.
                            let kept: Vec<_> = xd
                                .records()
                                .iter()
                                .filter(|r| r.application_name != app_name)
                                .cloned()
                                .collect();
                            xd.clear();
                            for r in kept {
                                xd.add_record(r);
                            }
                        } else {
                            xd.clear();
                        }
                    }
                }
                app.tabs[i].dirty = true;
                app.command_line
                    .push_output(crate::t!("XDATA: cleared.").as_ref());
            }
            _ => {
                app.command_line.push_error(
                    crate::t!("Usage: XDATA LIST | SET <app_name> <value> | CLEAR [app_name]")
                        .as_ref(),
                );
            }
        }
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "XDATA ",
    start: start_xdata_args,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "PRINTERS ",
    start: start_printers_args,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "EXPORTDWF ",
    start: start_exportdwf_args,
});

fn start_underlay_args(
    app: &mut OpenCADStudio,
    command_text: &str,
    i: usize,
) -> Option<Task<Message>> {
    let cmd = command_text;
    let sub = cmd
        .split_once(' ')
        .map(|(_, r)| r.trim().to_uppercase())
        .unwrap_or_default();
    let handles: Vec<document::Handle> = app.tabs[i]
        .scene
        .selected_entities()
        .iter()
        .map(|(h, _)| *h)
        .filter(|handle| !app.tabs[i].scene.is_layer_locked(*handle))
        .collect();
    if handles.is_empty() {
        app.command_line
            .push_error(crate::t!("UNDERLAY: select underlay entities first.").as_ref());
    } else {
        let parts: Vec<&str> = sub.splitn(2, char::is_whitespace).collect();
        let action = parts.first().copied().unwrap_or("");
        let arg = parts.get(1).copied().unwrap_or("").trim();
        let mut changed = 0usize;
        app.push_undo_snapshot(i, "UNDERLAY");
        for h in &handles {
            if let Some(document::EntityType::Underlay(ul)) = app.tabs[i]
                .scene
                .session
                .document
                .entities_mut()
                .find(|e| e.common().handle == *h)
            {
                match action {
                    "FADE" => {
                        if let Ok(v) = arg.parse::<u8>() {
                            ul.set_fade(v);
                            changed += 1;
                        }
                    }
                    "CONTRAST" => {
                        if let Ok(v) = arg.parse::<u8>() {
                            ul.set_contrast(v);
                            changed += 1;
                        }
                    }
                    "ON" => {
                        ul.set_on(true);
                        changed += 1;
                    }
                    "OFF" => {
                        ul.set_on(false);
                        changed += 1;
                    }
                    "CLIP" => match arg {
                        "ON" => {
                            ul.flags |= document::entities::UnderlayDisplayFlags::CLIPPING;
                            changed += 1;
                        }
                        "OFF" => {
                            ul.clear_clip();
                            changed += 1;
                        }
                        _ => {}
                    },
                    "MONO" => match arg {
                        "ON" => {
                            ul.set_monochrome(true);
                            changed += 1;
                        }
                        "OFF" => {
                            ul.set_monochrome(false);
                            changed += 1;
                        }
                        _ => {}
                    },
                    _ => {
                        // No sub-command: print status.
                        app.command_line.push_output(
                            crate::tf!(
                                "Underlay {:x}: fade={}, contrast={}, on={}, clip={}, mono={}",
                                h.value(),
                                ul.fade,
                                ul.contrast,
                                ul.is_on(),
                                ul.is_clipping(),
                                ul.is_monochrome(),
                            )
                            .as_ref(),
                        );
                    }
                }
            }
        }
        if changed > 0 {
            app.tabs[i].dirty = true;
            app.command_line
                .push_info(crate::tf!("Updated {changed} underlay(s).").as_ref());
        } else if !action.is_empty() {
            app.command_line.push_error(
                crate::t!("Usage: UNDERLAY [FADE <n>|CONTRAST <n>|ON|OFF|CLIP ON|OFF|MONO ON|OFF]")
                    .as_ref(),
            );
        }
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "UNDERLAY ",
    start: start_underlay_args,
});

/// The gathered objects: one kind at a time, then the option.
fn start_adjustsel_args(
    app: &mut OpenCADStudio,
    command_text: &str,
    i: usize,
) -> Option<Task<Message>> {
    let c = command_text;
    use crate::command::CadCommand;
    use crate::modules::insert::xadjust::{self, AdjustCommand};
    let mode = c["_ADJUSTSEL ".len()..].trim().to_string();
    let keep = xadjust::keeps(&mode);
    let name = xadjust::command_name(&mode);
    let objects: Vec<(document::Handle, document::EntityType)> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .filter(|(h, e)| keep(e) && !app.tabs[i].scene.is_layer_locked(*h))
        .map(|(h, e)| (h, e.clone()))
        .collect();
    match AdjustCommand::for_objects(&objects) {
        None => {}
        Some(Err(message)) => {
            app.command_line.push_error(crate::t!(message).as_ref());
            app.start_adjust_selection(i, name, &mode);
        }
        Some(Ok(command)) => {
            app.command_line.push_info(&command.prompt());
            app.command_line.set_step_options(command.options());
            app.tabs[i].active_cmd = Some(Box::new(command));
        }
    }
    // Repeating runs the command, not this step.
    Some(app.finish_dispatch(name))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "_ADJUSTSEL ",
    start: start_adjustsel_args,
});

/// `_ADJUSTAPPLY <BRIGHTNESS|CONTRAST|FADE|MONOCHROME> <value> <handles…>`
/// writes the value to every listed image or underlay, one undo step.
fn start_adjustapply_args(
    app: &mut OpenCADStudio,
    command_text: &str,
    i: usize,
) -> Option<Task<Message>> {
    let c = command_text;
    let mut parts = c.split_whitespace().skip(1);
    let prop = parts.next().unwrap_or("").to_string();
    let value: u8 = parts.next().and_then(|v| v.parse().ok()).unwrap_or(0);
    let handles: Vec<document::Handle> = parts
        .filter_map(|h| u64::from_str_radix(h, 16).ok())
        .map(document::Handle::new)
        .collect();
    app.push_undo_snapshot(i, "ADJUST");
    let mut changed = Vec::new();
    for h in &handles {
        let done = match app.tabs[i].scene.session.document.get_entity_mut(*h) {
            Some(document::EntityType::RasterImage(img)) => match prop.as_str() {
                "BRIGHTNESS" => {
                    img.brightness = value;
                    true
                }
                "CONTRAST" => {
                    img.contrast = value;
                    true
                }
                "FADE" => {
                    img.fade = value;
                    true
                }
                _ => false,
            },
            Some(document::EntityType::Underlay(u)) => match prop.as_str() {
                "CONTRAST" => {
                    u.set_contrast(value);
                    true
                }
                "FADE" => {
                    u.set_fade(value);
                    true
                }
                "MONOCHROME" => {
                    u.set_monochrome(value != 0);
                    true
                }
                _ => false,
            },
            _ => false,
        };
        if done {
            app.tabs[i].scene.reseed_derived_caches(*h);
            changed.push((*h, crate::scene::ChangeKind::Modified));
        }
    }
    if !changed.is_empty() {
        app.tabs[i].scene.bump_entities(&changed);
        app.tabs[i].dirty = true;
    }
    // The command used the set up; nothing stays chosen.
    app.tabs[i].scene.session.deselect_all();
    app.refresh_properties();
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "_ADJUSTAPPLY ",
    start: start_adjustapply_args,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "ANNOALLVISIBLE ",
    start: start_annoallvisible_args,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "ANNOAUTOSCALE ",
    start: start_annoautoscale_args,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "DATALINK ",
    start: start_datalink_args,
});

#[cfg(target_arch = "wasm32")]
inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["LANDXMLIMPORT"],
    start_landxmlimport_web
));

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "LANDXMLIMPORT ",
    start: start_landxmlimport_args,
});

/// The name of the workspace with ID `id`, or the ID itself to report
/// when there is none.
fn workspace_named_by_id(app: &OpenCADStudio, id: &str) -> Option<String> {
    Some(
        app.cui
            .resolved()
            .workspace_by_id(id)
            .map_or_else(|| id.to_string(), |w| w.name.clone()),
    )
}

/// ── WSCURRENT — the workspace: its menu bar, ribbon tabs, toolbars and
/// palettes, by name.
pub(super) fn start_wscurrent_args(
    app: &mut OpenCADStudio,
    command_text: &str,
    _i: usize,
) -> Option<Task<Message>> {
    let cmd = command_text;
    let value = cmd.trim_start_matches("WSCURRENT").trim().trim_matches('"');
    let wanted = match value.to_ascii_uppercase().as_str() {
        // Short forms of Classic and of All Tools (Ribbon).
        "C" => workspace_named_by_id(app, crate::ui::cui::CLASSIC_WORKSPACE),
        "R" => workspace_named_by_id(app, crate::ui::cui::RIBBON_WORKSPACE),
        // The name of a workspace OCS had before.
        "RIBBON" if app.find_workspace(value).is_none() => {
            workspace_named_by_id(app, crate::ui::cui::RIBBON_WORKSPACE)
        }
        "" => None,
        _ => Some(value.to_string()),
    };
    match wanted {
        None => {
            let names: Vec<String> = app
                .cui
                .resolved()
                .workspaces
                .iter()
                .map(|w| crate::ui::cui::workspace_title(&w.name))
                .collect();
            super::workspace_cmd::list_workspaces(app, &names);
        }
        Some(wanted) => match app.find_workspace(&wanted) {
            Some(name) => return Some(app.switch_workspace(&name)),
            None => app.command_line.push_error(&crate::tr!(
                "toolbar",
                "workspace-unknown",
                name = wanted
            )),
        },
    }
    Some(Task::none())
}

/// Bare WSCURRENT names the current workspace and asks for a new one.
fn start_wscurrent(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let _ = start_wscurrent_args(app, command_text, i);
    // The options are the workspaces the switch lists show.
    let names: Vec<String> = app
        .cui
        .resolved()
        .switch_list()
        .into_iter()
        .filter(|entry| !entry.is_separator())
        .map(|entry| crate::ui::cui::workspace_title(&entry.name))
        .collect();
    let c = crate::command::FreeTextValuePromptCommand::new(
        "WSCURRENT",
        crate::tf!("WSCURRENT  Enter new value [{}]:", names.join("/")).into_owned(),
    );
    app.command_line.push_info(&c.prompt());
    app.tabs[i].active_cmd = Some(Box::new(c));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["WSCURRENT"],
    start_wscurrent
));

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "WSCURRENT ",
    start: start_wscurrent_args,
});

/// ── WSSAVE — what is on screen kept as a workspace: asks its name.
pub(super) fn start_wssave_args(
    app: &mut OpenCADStudio,
    command_text: &str,
    _i: usize,
) -> Option<Task<Message>> {
    let title = command_text.trim_start_matches("WSSAVE").trim();
    match app.save_workspace_as(title) {
        Some(name) => app.command_line.push_output(&crate::tr!(
            "toolbar",
            "workspace-saved",
            name = crate::ui::cui::workspace_title(&name)
        )),
        None => app
            .command_line
            .push_error(&crate::tr!("toolbar", "workspace-bad-name")),
    }
    Some(Task::none())
}

inventory::submit!(crate::command::CommandStart {
    names: &["WSSAVE"],
    start: || {
        Box::new(crate::command::FreeTextValuePromptCommand::new(
            "WSSAVE",
            "WSSAVE  Enter name of workspace to save:",
        ))
    },
    internal: false,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "WSSAVE ",
    start: start_wssave_args,
});

/// ── WSSETTINGS — the workspaces, in the Customize window.
pub(super) fn start_wssettings(
    app: &mut OpenCADStudio,
    _command_text: &str,
    _i: usize,
) -> Option<Task<Message>> {
    Some(app.open_workspace_settings())
}

inventory::submit!(crate::app::commands::AppCommandStart {
    names: &["WSSETTINGS"],
    start: start_wssettings,
    internal: false,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "EXPORTPDF ",
    start: start_exportpdf_args,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "EXPORT ",
    start: start_exportpdf_args,
});

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["PLOTSTYLE"],
    start_plotstyle_args
));

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "PLOTSTYLE ",
    start: start_plotstyle_args,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "ANNOSCALE ",
    start: start_annoscale_args,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "SCALELISTEDIT ",
    start: start_scalelistedit_args,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "-SCALELISTEDIT ",
    start: start_scalelistedit_args,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "TABLE ",
    start: start_table_args,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "PUBLISH ",
    start: start_publish_args,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "-PUBLISH ",
    start: start_publish_args,
});

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["-PAGESETUP"],
    start_pagesetup_args
));

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "-PAGESETUP ",
    start: start_pagesetup_args,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "DATALINKUPDATE _RUN",
    start: start_datalinkupdate_run_args,
});

/// ── LIMITS — drawing/grid boundary for the active space ─────────────
fn start_limits(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::view::limits::LimitsCommand;
    let (min, max) = app.tabs[i]
        .scene
        .current_drawing_limits()
        .unwrap_or((glam::DVec2::ZERO, glam::DVec2::new(12.0, 9.0)));
    let command = LimitsCommand::new(min, max);
    app.command_line.push_info(&command.prompt());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["LIMITS"],
    start_limits
));

fn start_limits_on(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let enabled = cmd.ends_with("ON");
    if app.tabs[i].scene.session.drawing_limit_check_enabled() != enabled {
        app.push_undo_snapshot(i, "LIMITS");
        app.tabs[i].scene.session.set_drawing_limit_check(enabled);
        app.tabs[i].dirty = true;
    }
    app.command_line.push_output(
        crate::t!(if enabled {
            "Limits checking ON."
        } else {
            "Limits checking OFF."
        })
        .as_ref(),
    );
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["LIMITS ON", "LIMITS OFF"],
    start_limits_on
));

/// ISOPLANE — cycle the isometric drafting axis pair (F5).
fn start_isoplane(
    _app: &mut OpenCADStudio,
    _command_text: &str,
    _i: usize,
) -> Option<Task<Message>> {
    Some(Task::done(Message::StatusBar(StatusBarMsg::CycleIsoPlane)))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["ISOPLANE"],
    start_isoplane
));

/// ISODRAFT — enable or disable isometric drafting.
fn start_isodraft(
    _app: &mut OpenCADStudio,
    _command_text: &str,
    _i: usize,
) -> Option<Task<Message>> {
    Some(Task::done(Message::StatusBar(
        StatusBarMsg::ToggleIsometricDrafting,
    )))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["ISODRAFT"],
    start_isodraft
));

/// ── RIBBON / RIBBONCLOSE — show or hide the ribbon ───────────────────
fn start_ribbon(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    app.prefs.ribbon_closed = cmd == "RIBBONCLOSE";
    app.persist_settings_if_changed();
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["RIBBON", "RIBBONCLOSE"],
    start_ribbon
));

/// ── XDATA — read/write extended entity data ──────────────────────────
/// XDATA LIST             — show all xdata records on selected entities
/// XDATA SET <app> <str>  — append a string xdata value for <app>
/// XDATA CLEAR            — remove all xdata from selected entities
/// XDATA CLEAR <app>      — remove xdata for a specific application
fn start_xdata(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::command::SelectThenKeywordCommand;
    let has_sel = !app.tabs[i].scene.selected_entities().is_empty();
    let c = SelectThenKeywordCommand::new(
        "XDATA",
        "XDATA  [List / Clear]  (SET <app_name> <value> by typing):",
        vec![("List", "LIST", None), ("Clear", "CLEAR", None)],
        has_sel,
    );
    app.command_line.push_info(&c.prompt());
    app.tabs[i].active_cmd = Some(Box::new(c));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["XDATA"],
    start_xdata
));

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["PRINTALL", "PUBLISH"],
    start_printall
));

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["MULTIPLOT"],
    start_multiplot
));

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["PRINTERS"],
    start_printers
));

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["EXPORTPDF"],
    start_exportpdf
));

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["EXPORTDWF"],
    start_exportdwf
));

/// TRANSPARENCY — raster images show transparent pixels (ON) or
/// draw every pixel in its colour (OFF).
fn start_transparency(
    app: &mut OpenCADStudio,
    command_text: &str,
    i: usize,
) -> Option<Task<Message>> {
    let c = crate::modules::insert::image_transparency::TransparencyCommand::new();
    app.command_line.push_info(&c.prompt());
    app.tabs[i].active_cmd = Some(Box::new(c));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["TRANSPARENCY"],
    start_transparency
));

fn start_transparency_mode(
    app: &mut OpenCADStudio,
    command_text: &str,
    i: usize,
) -> Option<Task<Message>> {
    let cmd = command_text;
    use document::entities::ImageDisplayFlags;
    let images: Vec<(document::Handle, bool)> = app.tabs[i]
        .scene
        .selected_entities()
        .iter()
        .filter(|(handle, _)| !app.tabs[i].scene.is_layer_locked(*handle))
        .filter_map(
            |(handle, _)| match app.tabs[i].scene.session.document.get_entity(*handle) {
                Some(document::EntityType::RasterImage(image)) => Some((
                    *handle,
                    image.flags.contains(ImageDisplayFlags::TRANSPARENCY_ON),
                )),
                _ => None,
            },
        )
        .collect();
    let Some(&(_, first_on)) = images.first() else {
        return Some(Task::none());
    };
    let handles: Vec<document::Handle> = images.iter().map(|(handle, _)| *handle).collect();
    if cmd == "TRANSPARENCY MODE" {
        let c = crate::modules::insert::image_transparency::TransparencyCommand::mode(
            handles, first_on,
        );
        app.command_line.push_info(&c.prompt());
        app.tabs[i].active_cmd = Some(Box::new(c));
    } else {
        use ocs_model::media::image_source::set_white_background;
        let on = cmd != "TRANSPARENCY OFF";
        let white = cmd == "TRANSPARENCY WHITE";
        app.push_undo_snapshot(i, "TRANSPARENCY");
        let doc = &mut app.tabs[i].scene.session.document;
        for &handle in &handles {
            if white || cmd == "TRANSPARENCY SOURCE" {
                set_white_background(doc, handle, white);
            } else if let Some(document::EntityType::RasterImage(image)) =
                doc.get_entity_mut(handle)
            {
                image.flags.set(ImageDisplayFlags::TRANSPARENCY_ON, on);
            }
        }
        let changes: Vec<_> = handles
            .iter()
            .map(|handle| (*handle, crate::scene::ChangeKind::Modified))
            .collect();
        app.tabs[i].scene.bump_entities(&changes);
        app.tabs[i].dirty = true;
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &[
        "TRANSPARENCY MODE",
        "TRANSPARENCY ON",
        "TRANSPARENCY OFF",
        "TRANSPARENCY WHITE",
        "TRANSPARENCY SOURCE",
    ],
    start_transparency_mode
));

/// UNDERLAY — edit properties of selected PDF/DWF/DGN underlay entities.
/// Usage:
/// UNDERLAY FADE <0-80>
/// UNDERLAY CONTRAST <0-100>
/// UNDERLAY ON | OFF
/// UNDERLAY CLIP ON | OFF
/// UNDERLAY MONO ON | OFF
fn start_underlay(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::command::SelectThenKeywordCommand;
    let has_sel = !app.tabs[i].scene.selected_entities().is_empty();
    let c = SelectThenKeywordCommand::new(
        "UNDERLAY",
        "UNDERLAY  [Fade / Contrast / On / Off / Mono / Clip]:",
        vec![
            ("Fade", "FADE", Some("UNDERLAY  fade 0-100:")),
            ("Contrast", "CONTRAST", Some("UNDERLAY  contrast 0-100:")),
            ("On", "ON", None),
            ("Off", "OFF", None),
            ("Mono", "MONO", Some("UNDERLAY MONO  [On / Off]:")),
            ("Clip", "CLIP", Some("UNDERLAY CLIP  [On / Off]:")),
        ],
        has_sel,
    );
    app.command_line.push_info(&c.prompt());
    app.tabs[i].active_cmd = Some(Box::new(c));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["UNDERLAY"],
    start_underlay
));

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["ANNOALLVISIBLE"],
    start_annoallvisible
));

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["ANNOAUTOSCALE"],
    start_annoautoscale
));

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["DATALINK"],
    start_datalink
));

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["DATALINKUPDATE"],
    start_datalinkupdate
));

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["CREATEPOINTIMPORTFROMFILE"],
    start_createpointimportfromfile
));

/// View menu steps: move the view a quarter of its height that way.
fn pan_view_by_quarter(app: &mut OpenCADStudio, command_text: &str, i: usize, [x, y]: [f32; 2]) -> Option<Task<Message>> {
    let (vw, vh) = app.tabs[i].scene.selection.borrow().view.vp_size;
    let step = app.tabs[i].scene.active_model_tile_bounds(vw, vh).height * 0.25;
    app.tabs[i].scene.remember_current_view();
    app.pan_active_view(i, x * step, y * step, iced::time::Instant::now());
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(&["PANLEFT"], |app, cmd, i| {
    pan_view_by_quarter(app, cmd, i, [1.0, 0.0])
}));

inventory::submit!(crate::app::commands::AppCommandStart::new(&["PANRIGHT"], |app, cmd, i| {
    pan_view_by_quarter(app, cmd, i, [-1.0, 0.0])
}));

inventory::submit!(crate::app::commands::AppCommandStart::new(&["PANUP"], |app, cmd, i| {
    pan_view_by_quarter(app, cmd, i, [0.0, 1.0])
}));

inventory::submit!(crate::app::commands::AppCommandStart::new(&["PANDOWN"], |app, cmd, i| {
    pan_view_by_quarter(app, cmd, i, [0.0, -1.0])
}));

/// ── CLEANSCREEN — collapse the surrounding panels for a full canvas ──
fn set_clean_screen(app: &mut OpenCADStudio, want: bool) -> Option<Task<Message>> {
    if app.clean_screen_saved.clean_screen != want {
        return Some(Task::done(Message::Panels(PanelsMsg::ToggleCleanScreen)));
    }
    Some(Task::none())
}

inventory::submit!(crate::app::commands::AppCommandStart::new(&["CLEANSCREEN"], |app, _, _| {
    let want = !app.clean_screen_saved.clean_screen;
    set_clean_screen(app, want)
}));

inventory::submit!(crate::app::commands::AppCommandStart::new(&["CLEANSCREENON"], |app, _, _| {
    set_clean_screen(app, true)
}));

inventory::submit!(crate::app::commands::AppCommandStart::new(&["CLEANSCREENOFF"], |app, _, _| {
    set_clean_screen(app, false)
}));

/// ── COMMANDLINE / COMMANDLINEHIDE — show or hide the command line ──
/// Hidden, it still takes the typing; Dynamic Input shows the
/// prompt and what is typed at the cursor.
fn hide_command_line(app: &mut OpenCADStudio, command_text: &str, hidden: bool) -> Option<Task<Message>> {
    app.prefs.command_line_hidden = hidden;
    app.persist_settings_if_changed();
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(&["COMMANDLINE"], |app, cmd, _| {
    hide_command_line(app, cmd, false)
}));

inventory::submit!(crate::app::commands::AppCommandStart::new(&["COMMANDLINEHIDE"], |app, cmd, _| {
    hide_command_line(app, cmd, true)
}));

// Ctrl+9: one way or the other, as the command line stands.
inventory::submit!(crate::app::commands::AppCommandStart::new(&["COMMANDLINETOGGLE"], |app, cmd, _| {
    let hidden = !app.prefs.command_line_hidden;
    hide_command_line(app, cmd, hidden)
}));

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["EXPORT"],
    start_export
));

/// ADJUST / -IMAGEADJUST / PDFADJUST / DWFADJUST / DGNADJUST:
/// chosen images or underlays (pickfirst first), then the option
/// and the value.
fn start_adjust(app: &mut OpenCADStudio, command_text: &str, i: usize, mode: &str) -> Option<Task<Message>> {
    let cmd = command_text;
    let keep = crate::modules::insert::xadjust::keeps(mode);
    let chosen: Vec<document::Handle> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .filter(|(_, e)| keep(e))
        .map(|(h, _)| h)
        .collect();
    if !chosen.is_empty() {
        app.tabs[i]
            .scene
            .replace_selection(chosen.into_iter().collect());
        return Some(app.dispatch_command(&format!("_ADJUSTSEL {mode}")));
    }
    app.start_adjust_selection(i, cmd, mode);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(&["ADJUST"], |app, cmd, i| {
    start_adjust(app, cmd, i, "A")
}));

inventory::submit!(crate::app::commands::AppCommandStart::new(&["-IMAGEADJUST"], |app, cmd, i| {
    start_adjust(app, cmd, i, "I")
}));

inventory::submit!(crate::app::commands::AppCommandStart::new(&["PDFADJUST"], |app, cmd, i| {
    start_adjust(app, cmd, i, "P")
}));

inventory::submit!(crate::app::commands::AppCommandStart::new(&["DWFADJUST"], |app, cmd, i| {
    start_adjust(app, cmd, i, "W")
}));

inventory::submit!(crate::app::commands::AppCommandStart::new(&["DGNADJUST"], |app, cmd, i| {
    start_adjust(app, cmd, i, "G")
}));

inventory::submit!(crate::app::commands::AppCommandStart::new(&["CREATEPOINTMANUAL"], |app, cmd, i| {
    create_points_by(app, cmd, i, PointManualMode::Manual)
}));

inventory::submit!(crate::app::commands::AppCommandStart::new(&["CREATEPOINTNORTHINGEASTING"], |app, cmd, i| {
    create_points_by(app, cmd, i, PointManualMode::NorthingEasting)
}));

inventory::submit!(crate::app::commands::AppCommandStart::new(&["CREATEPOINTBEARING"], |app, cmd, i| {
    create_points_by(app, cmd, i, PointManualMode::Bearing)
}));

inventory::submit!(crate::app::commands::AppCommandStart::new(&["CREATEPOINTAZIMUTH"], |app, cmd, i| {
    create_points_by(app, cmd, i, PointManualMode::Azimuth)
}));

inventory::submit!(crate::app::commands::AppCommandStart::new(&["CREATEPOINTANGLE"], |app, cmd, i| {
    create_points_by(app, cmd, i, PointManualMode::Angle)
}));

inventory::submit!(crate::app::commands::AppCommandStart::new(&["CREATEPOINTDEFLECTION"], |app, cmd, i| {
    create_points_by(app, cmd, i, PointManualMode::Deflection)
}));

#[cfg(not(target_arch = "wasm32"))]
inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &[crate::app::sheet_publish::NEXT_STEP],
    start_next_step
));

inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &[crate::ui::points_menu::OPEN_COMMAND],
    start_open_command
));

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: crate::modules::civil::surface_pick::CROP_AREA_PICKED,
    start: start_crop_area_picked,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: crate::modules::civil::point_pick::CORRIDOR_PICKED,
    start: start_corridor_picked,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: crate::modules::civil::point_pick::CORRIDOR_RANGE_PICKED,
    start: start_corridor_range_picked,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: crate::modules::civil::point_pick::WINDOW_PICKED,
    start: start_window_picked,
});

inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &[crate::app::commands::point_tools::LEGACY_GATHERED],
    start_legacy_gathered
));

inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &[crate::modules::civil::point_convert::GATHERED],
    start_gathered
));

inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &[crate::app::commands::point_tools::PICK_INCLUDE],
    start_pick_include
));

inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &[crate::app::commands::point_tools::PICK_EXCLUDE],
    start_pick_exclude
));

inventory::submit!(crate::app::commands::AppCommandMatch {
    matches: |cmd| crate::modules::civil::point_object::Kind::of(cmd).is_some(),
    start: start_point_object,
});

inventory::submit!(crate::app::commands::AppCommandMatch {
    matches: |cmd| crate::modules::civil::point_slope::Kind::of(cmd).is_some(),
    start: start_point_slope,
});

inventory::submit!(crate::app::commands::AppCommandMatch {
    matches: |cmd| crate::modules::civil::point_surface::Kind::of(cmd).is_some(),
    start: start_point_surface,
});

inventory::submit!(crate::app::commands::AppCommandMatch {
    matches: |cmd| cmd == "WATERDROP",
    start: start_water_drop,
});

inventory::submit!(crate::app::commands::AppCommandMatch {
    matches: |cmd| crate::modules::civil::point_alignment::Kind::of(cmd).is_some(),
    start: start_point_alignment,
});

inventory::submit!(crate::app::commands::AppCommandMatch {
    matches: |cmd| crate::modules::civil::point_interp::Kind::of(cmd).is_some(),
    start: start_point_interp,
});

inventory::submit!(crate::app::commands::AppCommandMatch {
    matches: |cmd| crate::modules::civil::point_intersect::Kind::of(cmd).is_some(),
    start: start_point_intersect,
});

inventory::submit!(crate::app::commands::AppCommandMatch {
    matches: |cmd| crate::ui::points_menu::is_pending(cmd)
        || crate::modules::civil::SURFACES_PENDING.contains(&cmd),
    start: start_pending_points,
});

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["RECAP"],
    start_recap
));

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["ULAYERS"],
    start_ulayers
));

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["CREATEPOINTGROUP"],
    start_createpointgroup
));

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["CREATEPOINTSFROMCORRIDOR"],
    start_createpointsfromcorridor
));

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["CREATESURFACE"],
    start_createsurface
));

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["CREATEDETACHEDGRADINGSURF"],
    start_createdetachedgradingsurf
));

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["CORRIDOREXTRACTSURFACES"],
    start_corridorextractsurfaces
));

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["CREATECROPSURFACE"],
    start_createcropsurface
));

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["CREATESURFACEFROMPOINTCLOUD", "SURFACEFROMPOINTCLOUD"],
    start_createsurfacefrompointcloud
));

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: crate::modules::civil::cloud_pick::CLOUD_AREA_PICKED,
    start: start_cloud_area_picked,
});

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["CREATESURFACEGRIDFROMDEM"],
    start_createsurfacegridfromdem
));

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["CREATEBLOCKSFROMPOINTS"],
    start_createblocksfrompoints
));

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["REPLACELEGACYPOINTBLOCKS"],
    start_replacelegacypointblocks
));

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["CREATEPTGEODETICDIR"],
    start_createptgeodeticdir
));

/// PREVIEW opens the Plot Preview of the current layout or model view.
/// `PREVIEW path` and `-PREVIEW [path]` render the plot page to SVG through
/// the plot pipeline instead, including the plot style, and report its paper
/// size and scale before committing to paper.
fn start_preview_args(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    if cmd.trim() == "PREVIEW" {
        return Some(app.open_plot_preview());
    }
    let rest = cmd
        .trim_start_matches('-')
        .trim_start_matches("PREVIEW")
        .trim();
    let path = if rest.is_empty() {
        std::env::temp_dir().join(format!("ocs-preview-{}.svg", std::process::id()))
    } else {
        std::path::PathBuf::from(rest.trim_matches('"'))
    };
    match app.export_preview_svg(&path) {
        Ok((pages, bytes, (width, height), scale, style)) => {
            app.command_line.push_output(
                crate::tf!(
                    "Preview: {}  {pages} page(s), {width:.1}×{height:.1} mm, \
                     scale {scale:.4}, style {style}, {bytes} bytes",
                    path.display()
                )
                .as_ref(),
            );
        }
        Err(error) => app.command_line.push_error(&error),
    }
    Some(Task::none())
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["PREVIEW", "-PREVIEW"],
    start_preview_args
));

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "PREVIEW ",
    start: start_preview_args,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "-PREVIEW ",
    start: start_preview_args,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "OBJECTSCALE ADD ",
    start: start_objectscale_add_args,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "OBJECTSCALE DELETE ",
    start: start_objectscale_add_args,
});

/// STEPOUT [AP203|AP214|AP242] [file] — export the drawing's 3D objects
/// to STEP, exact B-reps where they have one (AP214 by default). With a
/// file named (a script or the automation server) it writes there without
/// a dialog.
fn start_stepout_any_case(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let rest = command_text.split_once(char::is_whitespace).map_or("", |(_, rest)| rest.trim());
    let (keyword, after) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
    let schema = crate::io::step::parse_schema(keyword);
    // A bare argument that names a file, not a schema: the default schema.
    let looks_like_file = |t: &str| t.contains(['.', '/', '\\', '"']);
    let (keyword, file) = match schema {
        Some(_) => (Some(keyword), after.trim()),
        None if looks_like_file(rest) => (None, rest),
        None => ((!keyword.is_empty()).then_some(keyword), ""),
    };
    let file = file.trim_matches('"');
    match keyword.map(crate::io::step::parse_schema) {
        None => app.step_schema = crate::io::step::Schema::Ap214,
        Some(Some(schema)) => app.step_schema = schema,
        Some(None) => {
            let error = format!(
                "unknown schema {} (AP203, AP214 or AP242)",
                keyword.unwrap_or("")
            );
            app.command_line
                .push_error(crate::tf!("STEPOUT: {error}").as_ref());
            return Some(Task::none());
        }
    }
    if !file.is_empty() {
        if app.tabs[i].scene.models.meshes.is_empty() {
            app.command_line
                .push_error(crate::t!("STEPOUT: no 3D mesh data in this drawing.").as_ref());
            return Some(Task::none());
        }
        let mut path = std::path::PathBuf::from(file);
        if path.extension().is_none() {
            path.set_extension("step");
        }
        return Some(Task::done(Message::ModelExchange(ModelExchangeMsg::StepExportPath(Some(path)))));
    }
    Some(Task::done(Message::ModelExchange(ModelExchangeMsg::StepExport)))
}

inventory::submit!(crate::app::commands::AppCommandMatch {
    matches: |cmd| ["STEPOUT", "EXPORTSTEP", "STPOUT"]
        .contains(&cmd.split_whitespace().next().unwrap_or("")),
    start: start_stepout_any_case,
});

inventory::submit!(crate::app::commands::AppCommandMatch {
    matches: |cmd| cmd.eq_ignore_ascii_case("ANNOUPDATE ALL")
        || cmd.eq_ignore_ascii_case("ANNOUPDATE A"),
    start: start_annoupdate_any_case,
});

#[cfg(test)]
mod tests {
    use crate::app::OpenCADStudio;

    fn fresh_app() -> OpenCADStudio {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        app
    }

    fn active_vport_icon_bits(app: &OpenCADStudio) -> Vec<(bool, bool)> {
        app.tabs[app.active_tab]
            .scene
            .session
            .document
            .vports
            .iter()
            .filter(|v| {
                v.name
                    .trim_start_matches('*')
                    .eq_ignore_ascii_case("active")
            })
            .map(|v| (v.ucsicon_lower, v.ucsicon_origin))
            .collect()
    }

    // The drawing's `*Active` VPORT is the source of truth for the icon:
    // opening a drawing adopts its on / at-origin bits.
    #[test]
    fn opening_a_drawing_adopts_the_ucs_icon_bits_of_its_active_vport() {
        let mut app = fresh_app();
        let i = app.active_tab;
        for (on, origin) in [(true, false), (false, true), (true, true)] {
            for v in app.tabs[i].scene.session.document.vports.iter_mut() {
                if v.name
                    .trim_start_matches('*')
                    .eq_ignore_ascii_case("active")
                {
                    v.ucsicon_lower = on;
                    v.ucsicon_origin = origin;
                }
            }
            app.prefs.show_ucs_icon = !on;
            app.prefs.ucs_icon_at_origin = !origin;
            app.adopt_view_display(i);
            assert_eq!(app.prefs.show_ucs_icon, on);
            assert_eq!(app.prefs.ucs_icon_at_origin, origin);
            assert_eq!(app.ribbon.show_ucs_icon, on);
        }
    }

    // UCSICON and the ribbon button write the new state into `*Active`, so a
    // save keeps what the user set.
    #[test]
    fn ucsicon_command_and_ribbon_toggle_write_the_active_vport() {
        let mut app = fresh_app();
        assert_eq!(active_vport_icon_bits(&app), vec![(true, true)]);
        let _ = app.dispatch_ribbon_command("UCSICON NOORIGIN");
        assert_eq!(active_vport_icon_bits(&app), vec![(true, false)]);
        let _ = app.dispatch_ribbon_command("UCSICON ORIGIN");
        assert_eq!(active_vport_icon_bits(&app), vec![(true, true)]);
        let _ = app.dispatch_ribbon_command("UCSICON OFF");
        assert_eq!(active_vport_icon_bits(&app), vec![(false, true)]);
        let _ = app.dispatch_ribbon_command("UCSICON TOGGLE");
        assert_eq!(active_vport_icon_bits(&app), vec![(true, true)]);
    }

    // Every new paper-space viewport shows its UCS icon, at the origin.
    #[test]
    fn new_paper_space_viewports_show_the_ucs_icon_at_the_origin() {
        use crate::modules::layout::mview::MviewCommand;
        use glam::DVec3;
        let vp = MviewCommand::viewport_from_corners(DVec3::ZERO, DVec3::new(10.0, 5.0, 0.0))
            .expect("viewport");
        assert!(vp.status.ucs_icon_visible);
        assert!(vp.status.ucs_icon_at_origin);

        let mut app = fresh_app();
        let i = app.active_tab;
        app.tabs[i]
            .scene
            .session
            .document
            .add_layout("Sheet")
            .unwrap();
        // The viewport a new layout opens with is OCS's own.
        app.tabs[i].scene.set_current_layout("Sheet".into());
        app.tabs[i].scene.add_layout_default_viewport("Sheet");
        let content = app.tabs[i].scene.layout_content_viewports();
        assert!(!content.is_empty());
        for h in content.iter() {
            match app.tabs[i].scene.session.document.get_entity(*h) {
                Some(document::EntityType::Viewport(v)) => {
                    assert!(v.status.ucs_icon_visible && v.status.ucs_icon_at_origin)
                }
                _ => panic!("content viewport missing"),
            }
        }
    }

    // The UCS Icon ribbon button flips the icon on each click (and its
    // highlight follows) instead of opening the UCSICON prompt.
    #[test]
    fn the_ucs_icon_ribbon_button_toggles_the_icon() {
        use crate::modules::{ModuleEvent, RibbonItem};
        let mut app = fresh_app();
        let i = app.active_tab;
        let ribbon = crate::ui::ribbon::Ribbon::new();
        let event = ribbon
            .module_groups("view")
            .iter()
            .flat_map(|g| g.tools.iter())
            .find_map(|item| match item {
                RibbonItem::LargeTool(t) if t.id == "UCSICON" => Some(t.event.clone()),
                _ => None,
            })
            .expect("a UCSICON tool in the View ribbon");
        let ModuleEvent::Command(cmd) = event else {
            panic!("the UCSICON button runs a command");
        };
        let before = app.prefs.show_ucs_icon;
        let _ = app.dispatch_ribbon_command(&cmd);
        assert_eq!(app.prefs.show_ucs_icon, !before);
        assert_eq!(app.ribbon.show_ucs_icon, !before);
        assert!(app.tabs[i].active_cmd.is_none(), "no prompt is left open");
        let _ = app.dispatch_ribbon_command(&cmd);
        assert_eq!(app.prefs.show_ucs_icon, before);
        assert_eq!(app.ribbon.show_ucs_icon, before);
    }

    #[test]
    fn redraw_requests_and_leaves_geometry_untouched() {
        let mut app = fresh_app();
        let i = app.active_tab;
        let geom_before = app.tabs[i].scene.epochs.geometry_epoch;
        let block_before = app.tabs[i].scene.epochs.block_epoch;
        let _ = app.run_command_line("REDRAW");
        assert!(
            app.tabs[i].scene.refresh_pending_any(),
            "REDRAW must leave a pending force request"
        );
        assert_eq!(
            app.tabs[i].scene.epochs.geometry_epoch, geom_before,
            "REDRAW must not regen"
        );
        assert_eq!(
            app.tabs[i].scene.epochs.block_epoch, block_before,
            "REDRAW must not regen blocks"
        );
    }

    #[test]
    fn aliases_route_like_full_verbs() {
        let mut full = fresh_app();
        let mut short = fresh_app();
        let _ = full.run_command_line("REDRAW");
        let _ = short.run_command_line("R");
        let i = full.active_tab;
        assert!(
            short.tabs[i].scene.refresh_pending_any(),
            "'R' must trigger REDRAW"
        );
        assert_eq!(
            short.tabs[i].scene.refresh_pending_any(),
            full.tabs[i].scene.refresh_pending_any(),
            "'R' and 'REDRAW' must leave the same refresh state"
        );
    }

    #[test]
    fn redrawall_marks_all_tiles() {
        let mut app = fresh_app();
        let i = app.active_tab;
        let _ = app.run_command_line("REDRAWALL");
        assert!(
            app.tabs[i].scene.refresh_pending_any(),
            "REDRAWALL must leave a force request"
        );
    }

    #[test]
    fn regen_rebuilds_but_does_not_dirty_document() {
        let mut app = fresh_app();
        let i = app.active_tab;
        let geom_before = app.tabs[i].scene.epochs.geometry_epoch;
        let block_before = app.tabs[i].scene.epochs.block_epoch;
        app.tabs[i].dirty = false;
        let _ = app.run_command_line("REGEN");
        assert_ne!(
            app.tabs[i].scene.epochs.geometry_epoch, geom_before,
            "REGEN must regenerate geometry"
        );
        assert_ne!(
            app.tabs[i].scene.epochs.block_epoch, block_before,
            "REGEN must regenerate block epoch"
        );
        assert!(
            !app.tabs[i].dirty,
            "REGEN must NOT mark the document as modified (no DB change)"
        );
        let _ = app.run_command_line("REGENALL");
        assert!(
            !app.tabs[i].dirty,
            "REGENALL must not dirty the document either"
        );
    }

    #[test]
    fn regen_rebuilds_the_mesh_map_rather_than_only_bumping_the_epoch() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;

        let stale = document::Handle::new(0xDEAD);
        app.tabs[i].scene.models.meshes.insert(stale, stale_mesh());
        let epoch_before = app.tabs[i].scene.epochs.geometry_epoch;

        let _ = app.run_command_line("REGEN");

        assert!(
            !app.tabs[i].scene.models.meshes.contains_key(&stale),
            "REGEN left a stale mesh",
        );
        assert_ne!(
            app.tabs[i].scene.epochs.geometry_epoch, epoch_before,
            "REGEN did not bump the geometry epoch",
        );
    }

    #[test]
    fn the_isolines_slider_rebuilds_once_on_release_and_not_while_dragging() {
        use crate::app::Message;

        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;

        let seed = |app: &mut OpenCADStudio, i: usize| {
            let stale = document::Handle::new(0xBEEF);
            app.tabs[i].scene.models.meshes.insert(stale, stale_mesh());
            stale
        };
        let stale = seed(&mut app, i);

        for value in [4i16, 3, 2, 1, 0] {
            let _ = app.update(Message::Options(
                crate::ui::window::options::OptionsMsg::IsolinesChanged(value),
            ));
        }
        assert!(
            app.tabs[i].scene.models.meshes.contains_key(&stale),
            "the drag itself must not rebuild the meshes",
        );
        assert_eq!(app.tabs[i].scene.session.document.header.isolines, 0);

        let _ = app.update(Message::Options(
            crate::ui::window::options::OptionsMsg::IsolinesReleased,
        ));
        assert!(
            !app.tabs[i].scene.models.meshes.contains_key(&stale),
            "releasing after a change rebuilds them",
        );

        let stale = seed(&mut app, i);
        let _ = app.update(Message::Options(
            crate::ui::window::options::OptionsMsg::IsolinesChanged(0),
        ));
        let _ = app.update(Message::Options(
            crate::ui::window::options::OptionsMsg::IsolinesReleased,
        ));
        assert!(
            app.tabs[i].scene.models.meshes.contains_key(&stale),
            "releasing without a change must rebuild nothing",
        );
    }

    fn stale_mesh() -> crate::scene::model::mesh_model::MeshLodSet {
        crate::scene::model::mesh_model::MeshLodSet {
            lods: Default::default(),
            triangle_bvhs: Default::default(),
            effective_layer: None,
            backdrop: false,
            material: None,
            face_materials: Default::default(),
            visual_style: None,
            complete: true,
            edge_verts: Default::default(),
            edge_verts_low: Default::default(),
            edge_vert_colors: Vec::new(),
            curved_gens: Default::default(),
            metrics: Default::default(),
            brep_snaps: None,
            world_aabb: [0.0; 4],
            z_aabb: [0.0; 2],
            instance_source: None,
            instance_transform: None,
            instance_handle: None,
            instance_path: Default::default(),
            instance_color: None,
            edge_color: None,
            edge_weight_px: None,
            instance_aabb: None,
            cached_interaction_aabb: Default::default(),
            display_lods: Default::default(),
        }
    }
}

#[cfg(test)]
mod printers_command_tests {
    use crate::app::OpenCADStudio;

    #[test]
    fn printers_reports_the_default_and_the_list() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let before = app.command_line.history.len();
        let _ = app.run_command_line("PRINTERS");
        let lines: Vec<String> = app.command_line.history[before..]
            .iter()
            .map(|line| line.text.clone())
            .collect();
        // One line for the default printer, at least one for the list (a
        // count and names, "none", or the system's error).
        assert!(lines.len() >= 2, "{lines:?}");
    }
}

// The web build picks the file instead (`start_landxmlimport_web`).
#[cfg(not(target_arch = "wasm32"))]
inventory::submit!(crate::command::CommandStart::new(
    &["LANDXMLIMPORT"],
    || Box::new(crate::command::FreeTextValuePromptCommand::new(
        "LANDXMLIMPORT",
        "LANDXMLIMPORT  path to the .xml file:"
    ))
));

inventory::submit!(crate::command::CommandStart::new(
    &["CONVERTCADPOINTS"],
    || Box::new(crate::modules::civil::point_convert::selection())
));
