//! The commands that plot, publish and export the sheets.

use super::*;

/// ── Plot Style Editor GUI ─────────────────────────────────────
pub(super) fn start_plotstylepanel(
    _app: &mut OpenCADStudio,
    _command_text: &str,
    _i: usize,
) -> Option<Task<Message>> {
    Some(Task::done(Message::Plot(PlotMsg::StylePanelOpen)))
}

/// ── Plot / Page Setup ──────────────────────────────────────────
/// PLOT / PRINT open the full plot dialog (printer, paper, scale,
/// options); EXPORT / EXPORTPDF stay a direct PDF export.
pub(super) fn start_plot(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    // DXEVAL: the plot command compares extraction tables
    // before its dialog opens; -PLOT does not.
    if let Some(task) = app.evaluate_extraction_tables(
        i,
        crate::app::commands::extraction_eval::EVENT_PLOT,
        Some(Message::Command(cmd.to_string())),
    ) {
        return Some(task);
    }
    Some(Task::done(Message::Plot(PlotMsg::DialogOpen)))
}

/// PNGOUT / JPGOUT / BMPOUT / TIFOUT / SVGOUT / WMFOUT — the selected objects as
/// an image file.
pub(super) fn start_pngout(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let handles: Vec<_> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(h, _)| h)
        .collect();
    if handles.is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let select = SelectObjectsCommand::new(cmd);
        app.command_line.push_info(&select.prompt());
        app.tabs[i].active_cmd = Some(Box::new(select));
    } else {
        return Some(app.raster_out(cmd, &handles));
    }
    Some(app.finish_dispatch(command_text))
}

/// EXPORTSVG — the same direct export, but the save dialog
/// proposes the SVG device's defaults (`stem.svg`).
pub(super) fn start_exportsvg(
    app: &mut OpenCADStudio,
    _command_text: &str,
    _i: usize,
) -> Option<Task<Message>> {
    app.plot_ui.plot_dialog.to_file = true;
    app.plot_ui.plot_dialog.file_svg = true;
    app.plot_ui.plot_dialog.file_dwf = false;
    app.plot_ui.plot_dialog.file_image = false;
    Some(Task::done(Message::Plot(PlotMsg::Export)))
}

pub(super) fn start_pagesetup(
    _app: &mut OpenCADStudio,
    _command_text: &str,
    _i: usize,
) -> Option<Task<Message>> {
    Some(Task::done(Message::Plot(PlotMsg::DialogOpen)))
}

/// PRINTERS <name> — what that printer reports about its sheets
/// and printable area (asks the driver; may take a moment for an
/// offline network queue).
pub(super) fn start_printers_args(
    app: &mut OpenCADStudio,
    command_text: &str,
    _i: usize,
) -> Option<Task<Message>> {
    let cmd = command_text;
    let name = cmd["PRINTERS ".len()..].trim();
    for line in crate::output::print_to_printer::printer_media_report(name) {
        app.command_line.push_output(&line);
    }
    Some(app.finish_dispatch(command_text))
}

/// EXPORTDWF <file.dwf> [ALL] — the direct form of EXPORTPDF,
/// writing a DWF with one sheet for each page.
pub(super) fn start_exportdwf_args(
    app: &mut OpenCADStudio,
    command_text: &str,
    _i: usize,
) -> Option<Task<Message>> {
    let cmd = command_text;
    let rest = cmd
        .split_once(' ')
        .map(|(_, rest)| rest.trim())
        .unwrap_or("");
    let (path_text, all_layouts) = match rest.rsplit_once(char::is_whitespace) {
        Some((head, tail)) if tail.eq_ignore_ascii_case("ALL") => (head.trim(), true),
        _ => (rest, false),
    };
    let path_text = path_text.trim().trim_matches('"');
    if path_text.is_empty() {
        app.command_line
            .push_error(crate::t!("Usage: EXPORTDWF <file.dwf> [ALL]").as_ref());
        return Some(Task::none());
    }
    let path = std::path::PathBuf::from(path_text);
    match app.export_dwf_direct(&path, all_layouts) {
        Ok((sheets, bytes, (width, height))) => {
            app.command_line.push_output(&crate::tf!(
                "Exported: {}  {sheets} sheet(s), {bytes} bytes, {width:.1}×{height:.1} mm",
                path.display()
            ));
        }
        Err(error) => {
            app.command_line.push_error(&error);
        }
    }
    Some(Task::none())
}

pub(super) fn start_exportpdf_args(
    app: &mut OpenCADStudio,
    command_text: &str,
    _i: usize,
) -> Option<Task<Message>> {
    let cmd = command_text;
    let rest = cmd
        .split_once(' ')
        .map(|(_, rest)| rest.trim())
        .unwrap_or("");
    let (path_text, all_layouts) = match rest.rsplit_once(char::is_whitespace) {
        Some((head, tail)) if tail.eq_ignore_ascii_case("ALL") => (head.trim(), true),
        _ => (rest, false),
    };
    let path_text = path_text.trim().trim_matches('"');
    if path_text.is_empty() {
        app.command_line
            .push_error(crate::t!("Usage: EXPORTPDF <file.pdf> [ALL]").as_ref());
        return Some(Task::none());
    }
    let path = std::path::PathBuf::from(path_text);
    match app.export_pdf_direct(&path, all_layouts) {
        Ok((pages, bytes, (width, height))) => {
            app.command_line.push_output(
                crate::tf!(
                    "Exported: {}  {pages} page(s), {bytes} bytes, {width:.1}×{height:.1} mm",
                    path.display()
                )
                .as_ref(),
            );
        }
        Err(error) => {
            app.command_line.push_error(&error);
        }
    }
    Some(Task::none())
}

/// PLOTSTYLE — load or clear CTB/STB plot style table
pub(super) fn start_plotstyle_args(
    app: &mut OpenCADStudio,
    command_text: &str,
    _i: usize,
) -> Option<Task<Message>> {
    let cmd = command_text;
    let sub = cmd
        .split_once(' ')
        .map(|(_, r)| r.trim().to_uppercase())
        .unwrap_or_default();
    match sub.as_str() {
        "CLEAR" | "NONE" => {
            return Some(Task::done(Message::Plot(PlotMsg::StyleClear)));
        }
        "" | "LOAD" => {
            let active = app
                .plot_style_panel
                .active_plot_style
                .as_ref()
                .map(|t| crate::tf!("Active: {}", t.name).into_owned())
                .unwrap_or_else(|| crate::t!("No plot style loaded.").into_owned());
            app.command_line.push_info(&active);
            return Some(Task::done(Message::Plot(PlotMsg::StyleLoad)));
        }
        "?" | "STATUS" => {
            let msg = app
                .plot_style_panel
                .active_plot_style
                .as_ref()
                .map(|t| {
                    crate::tf!(
                        "Plot style: {}  ({} color overrides)",
                        t.name,
                        t.aci_entries.iter().filter(|e| e.color.is_some()).count()
                    )
                    .into_owned()
                })
                .unwrap_or_else(|| crate::t!("No plot style table loaded.").into_owned());
            app.command_line.push_output(&msg);
        }
        _ => {
            app.command_line
                .push_error(crate::t!("Usage: PLOTSTYLE [LOAD | CLEAR | STATUS]").as_ref());
        }
    }
    Some(app.finish_dispatch(command_text))
}

/// PUBLISH <file.pdf> [sheets…] — batch publish without the dialog:
/// every named layout (or all paper layouts) into one multi-page
/// PDF, each sheet with its own page setup, with per-sheet status.
pub(super) fn start_publish_args(
    app: &mut OpenCADStudio,
    command_text: &str,
    i: usize,
) -> Option<Task<Message>> {
    let cmd = command_text;
    let line = cmd.trim_start_matches('-');
    let rest = line
        .split_once(char::is_whitespace)
        .map(|(_, rest)| rest.trim())
        .unwrap_or("");
    // PUBLISH <list.style_dialogs.dsd>: the sheets of a sheet list, from every
    // drawing it names.
    #[cfg(not(target_arch = "wasm32"))]
    if crate::io::dsd::is_sheet_list_path(rest) {
        let path = std::path::PathBuf::from(rest.trim_matches('"'));
        return Some(app.start_sheet_publish(&path));
    }
    let (path_text, sheet_text) = if let Some(stripped) = rest.strip_prefix('"') {
        match stripped.split_once('"') {
            Some((path, tail)) => (path, tail.trim()),
            None => (stripped, ""),
        }
    } else {
        match rest.split_once(char::is_whitespace) {
            Some((path, tail)) => (path, tail.trim()),
            None => (rest, ""),
        }
    };
    if path_text.is_empty() {
        app.command_line
            .push_error(crate::t!("Usage: PUBLISH <file.pdf> [sheet names…]").as_ref());
        return Some(Task::none());
    }
    let available: Vec<String> = app.tabs[i]
        .scene
        .layout_names()
        .into_iter()
        .filter(|name| name != "Model")
        .collect();
    let mut names: Vec<String> = Vec::new();
    if !sheet_text.is_empty() {
        let requested: Vec<&str> = if sheet_text.contains(',') {
            sheet_text.split(',').collect()
        } else {
            sheet_text.split_whitespace().collect()
        };
        for sheet in requested {
            let sheet = sheet.trim().trim_matches('"').trim();
            if sheet.is_empty() {
                continue;
            }
            match available
                .iter()
                .find(|name| name.eq_ignore_ascii_case(sheet))
            {
                Some(name) => names.push(name.clone()),
                None => {
                    app.command_line.push_error(
                        crate::tf!(
                            "PUBLISH: no layout named '{sheet}'. Layouts: {}",
                            available.join(", ")
                        )
                        .as_ref(),
                    );
                    return Some(Task::none());
                }
            }
        }
    } else {
        names = available.clone();
    }
    let path = std::path::PathBuf::from(path_text);
    app.command_line.push_output(
        crate::tf!("Publishing {} sheet(s) to {}", names.len(), path.display()).as_ref(),
    );
    match app.export_pdf_layout_names(&path, &names) {
        Ok((pages, bytes, sheets)) => {
            for (name, (_, width, height)) in names.iter().zip(sheets.iter()) {
                app.command_line
                    .push_output(crate::tf!("  {name}: {width:.1}×{height:.1} mm").as_ref());
            }
            app.command_line.push_output(
                crate::tf!(
                    "Published: {}  {pages} page(s), {bytes} bytes",
                    path.display()
                )
                .as_ref(),
            );
        }
        Err(error) => {
            app.command_line.push_error(&error);
        }
    }
    Some(Task::none())
}

/// PAGESETUP is folded into the unified plot dialog. Its scriptable
/// form manages the named page setups the drawing already stores in
/// its ACAD_PLOTSETTINGS dictionary:
/// -PAGESETUP SAVE <name>    capture the current layout's setup
/// -PAGESETUP APPLY <name>   apply it to the current layout
/// -PAGESETUP RENAME <old> <new>
/// -PAGESETUP LIST
/// -PAGESETUP DELETE <name>
pub(super) fn start_pagesetup_args(
    app: &mut OpenCADStudio,
    command_text: &str,
    i: usize,
) -> Option<Task<Message>> {
    let cmd = command_text;
    let rest = cmd.trim_start_matches("-PAGESETUP").trim();
    let mut words = rest.split_whitespace();
    let action = words.next().unwrap_or("").to_uppercase();
    let name = words.next().unwrap_or("");
    match action.as_str() {
        "" => app.command_line.push_error(
            crate::t!(
                "Usage: -PAGESETUP SAVE <name> | APPLY <name> | RENAME <old> <new> | DELETE <name> | LIST"
            )
            .as_ref(),
        ),
        "SAVE" => {
            if name.is_empty() {
                app.command_line.push_error(
                    crate::t!("-PAGESETUP SAVE: name the setup.").as_ref(),
                );
                return Some(Task::none());
            }
            if app.tabs[i].scene.session.current_layout == "Model" {
                app.command_line.push_error(
                    crate::t!("-PAGESETUP: switch to a paper layout first.").as_ref(),
                );
                return Some(Task::none());
            }
            let Some(ps) = app.tabs[i].scene.session.effective_plot_settings() else {
                app.command_line.push_error(
                    crate::t!("-PAGESETUP: this layout has no plot settings.")
                        .as_ref(),
                );
                return Some(Task::none());
            };
            app.push_undo_snapshot(i, "-PAGESETUP SAVE");
            app.tabs[i].scene.page_setup_save(name, ps);
            app.tabs[i].dirty = true;
            app.command_line.push_output(
                crate::tf!("PAGESETUP: saved '{name}'.").as_ref(),
            );
        }
        "APPLY" | "SET" => {
            let Some(mut ps) = app.tabs[i].scene.page_setup_get(name) else {
                app.command_line.push_error(
                    crate::tf!("-PAGESETUP: no setup named '{name}'.").as_ref(),
                );
                return Some(Task::none());
            };
            if app.tabs[i].scene.session.current_layout == "Model" {
                app.command_line.push_error(
                    crate::t!("-PAGESETUP: switch to a paper layout first.").as_ref(),
                );
                return Some(Task::none());
            }
            let layout = app.tabs[i].scene.session.current_layout.clone();
            ps.page_name = name.to_string();
            app.push_undo_snapshot(i, "-PAGESETUP APPLY");
            app.tabs[i]
                .scene
                .set_layout_plot_settings(&layout, &ps);
            app.tabs[i].dirty = true;
            app.command_line.push_output(
                crate::tf!(
                    "PAGESETUP: applied '{name}' to {layout}: {:.1}×{:.1} mm, style {}",
                    ps.paper_width,
                    ps.paper_height,
                    if ps.current_style_sheet.is_empty() {
                        "None"
                    } else {
                        ps.current_style_sheet.as_str()
                    }
                )
                .as_ref(),
            );
        }
        "RENAME" => {
            let new = words.next().unwrap_or("");
            if name.is_empty() || new.is_empty() {
                app.command_line.push_error(
                    crate::t!("-PAGESETUP RENAME: give the old and new names.")
                        .as_ref(),
                );
                return Some(Task::none());
            }
            if app.tabs[i].scene.page_setup_get(name).is_none() {
                app.command_line.push_error(
                    crate::tf!("-PAGESETUP: no setup named '{name}'.").as_ref(),
                );
                return Some(Task::none());
            }
            app.push_undo_snapshot(i, "-PAGESETUP RENAME");
            app.tabs[i].scene.page_setup_rename(name, new);
            app.tabs[i].dirty = true;
            app.command_line.push_output(
                crate::tf!("PAGESETUP: renamed '{name}' to '{new}'.").as_ref(),
            );
        }
        "DELETE" | "DEL" => {
            if app.tabs[i].scene.page_setup_get(name).is_none() {
                app.command_line.push_error(
                    crate::tf!("-PAGESETUP: no setup named '{name}'.").as_ref(),
                );
                return Some(Task::none());
            }
            app.push_undo_snapshot(i, "-PAGESETUP DELETE");
            app.tabs[i].scene.page_setup_delete(name);
            app.tabs[i].dirty = true;
            app.command_line
                .push_output(crate::tf!("PAGESETUP: deleted '{name}'.").as_ref());
        }
        "LIST" => {
            let names = app.tabs[i].scene.page_setup_names();
            if names.is_empty() {
                app.command_line
                    .push_info(crate::t!("No named page setups.").as_ref());
            } else {
                app.command_line
                    .push_output(crate::t!("Named page setups:").as_ref());
                for name in names {
                    let Some(ps) = app.tabs[i].scene.page_setup_get(&name) else {
                        continue;
                    };
                    let style = if ps.current_style_sheet.is_empty() {
                        "None".to_string()
                    } else {
                        ps.current_style_sheet.clone()
                    };
                    app.command_line.push_output(
                        crate::tf!(
                            "  {name}: {:.1}×{:.1} mm  style={style}",
                            ps.paper_width,
                            ps.paper_height
                        )
                        .as_ref(),
                    );
                }
            }
        }
        other => {
            app.command_line.push_error(
                crate::tf!("-PAGESETUP: unknown option '{other}'.").as_ref(),
            );
        }
    }
    Some(Task::none())
}

/// PUBLISH: the layouts of the drawing, each with its own page
/// setup, into one multi-page PDF or to the printer.
pub(super) fn start_printall(
    _app: &mut OpenCADStudio,
    _command_text: &str,
    _i: usize,
) -> Option<Task<Message>> {
    Some(Task::done(Message::Print(PrintMsg::AllOpen)))
}

/// MULTIPLOT: automatically detect Model Space drawing frames and batch export PDFs.
pub(super) fn start_multiplot(
    _app: &mut OpenCADStudio,
    _command_text: &str,
    _i: usize,
) -> Option<Task<Message>> {
    Some(Task::done(Message::MultiPlot(MultiPlotMsg::Open)))
}

/// PRINTERS — what the system reports about printing, on the
/// command line: the default printer, every printer it lists (or
/// why it could not), and how a plot will reach them. The report
/// a user pastes into a bug report instead of a screenshot.
pub(super) fn start_printers(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    for line in crate::output::print_to_printer::printer_report() {
        app.command_line.push_output(&line);
    }
    Some(app.finish_dispatch(command_text))
}

pub(super) fn start_exportpdf(
    app: &mut OpenCADStudio,
    _command_text: &str,
    _i: usize,
) -> Option<Task<Message>> {
    app.plot_ui.plot_dialog.file_svg = false;
    app.plot_ui.plot_dialog.file_dwf = false;
    app.plot_ui.plot_dialog.file_image = false;
    Some(Task::done(Message::Plot(PlotMsg::Export)))
}

/// EXPORTDWF — the same direct export, with the save dialog
/// proposing `stem.dwf`.
pub(super) fn start_exportdwf(
    app: &mut OpenCADStudio,
    _command_text: &str,
    _i: usize,
) -> Option<Task<Message>> {
    app.plot_ui.plot_dialog.to_file = true;
    Some(Task::done(Message::Plot(PlotMsg::ExportDwf)))
}

pub(super) fn start_export(app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    // An image device left in the Plot dialog is not an export
    // format: EXPORT offers PDF, SVG and DWF (#3901).
    app.plot_ui.plot_dialog.file_image = false;
    Some(Task::done(Message::Plot(PlotMsg::Export)))
}

/// A sheet list PUBLISH's step between two drawings.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn start_next_step(
    app: &mut OpenCADStudio,
    _command_text: &str,
    _i: usize,
) -> Option<Task<Message>> {
    Some(app.sheet_publish_step())
}
