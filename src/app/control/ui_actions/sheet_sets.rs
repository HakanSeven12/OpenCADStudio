//! The Sheet Set Manager, the Plot dialog and Print All.

use super::*;
use crate::ui::window::print_all::PrintMsg;
use crate::ui::window::plot::PlotMsg;

impl OpenCADStudio {
    /// The step of the action `name`, or `None` when it is not one of these.
    pub(super) fn ui_sheet_sets_action(&mut self, name: &str, req: &Value) -> Result<Option<UiStep>, Value> {
        let msg = match name {
            "plot_printer" => self.ui_plot_printer(req)?,
            // The Plot dialog's Plot / Export button. With the dialog closed,
            // a commit would still plot its last settings and save them.
            "plot_commit" => {
                if !self.focus_dialog(crate::app::ModalKind::Plot) {
                    return Err(failure("no_dialog", "The Plot dialog is not open"));
                }
                Message::Plot(PlotMsg::Dlg(crate::ui::window::plot::PlotDlgMsg::Commit))
            }
            "sheet_set" => return self.ui_sheet_set(req).map(Some),
            "print_all" => return self.ui_print_all(req).map(Some),
            _ => return Ok(None),
        };
        Ok(Some(UiStep::Send(Box::new(msg))))
    }

    /// Pick the Plot dialog's output device: a printer name, "pdf", "svg"
    /// or "image".
    fn ui_plot_printer(&mut self, req: &Value) -> Result<Message, Value> {
        use crate::ui::window::plot::{PlotDlgMsg, OUT_IMAGE, OUT_PDF, OUT_SVG};
        if !self.focus_dialog(crate::app::ModalKind::Plot) {
            return Err(failure("no_dialog", "The Plot dialog is not open"));
        }
        let device = match string(req, "value")? {
            "pdf" => OUT_PDF.to_string(),
            "svg" => OUT_SVG.to_string(),
            "image" => OUT_IMAGE.to_string(),
            other => other.to_string(),
        };
        Ok(Message::Plot(PlotMsg::Dlg(PlotDlgMsg::Printer(device))))
    }

    /// Sheet Set Manager and its dialogs: "open=<dst>", "tab=list|views|model",
    /// "select=<target>", "activate=<target>", "menu=<action>:<target>"
    /// (open, new_sheet, new_subset, import, rename, remove, properties,
    /// close; a target is a sheet number or title, a subset name or
    /// "set"), "import_file=<dwg>", "new" (wizard), "existing=0|1",
    /// "step=<n>", "name=", "description=", "folder=", "hierarchy=0|1",
    /// "add_folder=<dir>", "layout=<i>:0|1", "wizard_props",
    /// "row=<i>:<value>", "prompt=0|1:<row>", "template=<file>",
    /// "custom=<i>:<value>", "add_custom", "custom_name=", "custom_default=",
    /// "custom_owner=0|1", "add_custom_ok", "number=", "title=",
    /// "file_name=", "pick_layout=<i>", "ok", "cancel".
    fn ui_sheet_set(&mut self, req: &Value) -> Result<UiStep, Value> {
        use crate::ui::window::sheet_set::{
            FieldId as F, MenuAction as A, SheetSetMsg as M, SsmTab, WizardMsg as W,
        };
        let value = string(req, "value")?;
        let (key, arg) = value.split_once('=').unwrap_or((value, ""));
        let target = |app: &Self, spec: &str| {
            app.sheet_set_target(spec)
                .ok_or_else(|| failure("invalid_value", "No such sheet set component"))
        };
        let index_value = |spec: &str| -> Result<(usize, String), Value> {
            let (i, v) = spec.split_once(':').unwrap_or((spec, ""));
            Ok((
                i.parse()
                    .map_err(|_| failure("invalid_value", "Expected <index>:<value>"))?,
                v.to_string(),
            ))
        };
        Ok(UiStep::Send(Box::new(Message::SheetSet(match key {
            "open" => M::OpenPicked(Some(std::path::PathBuf::from(arg))),
            "import_file" => M::ImportPicked(Some(std::path::PathBuf::from(arg))),
            "tab" => M::Tab(match arg {
                "views" => SsmTab::SheetViews,
                "model" => SsmTab::ModelViews,
                _ => SsmTab::SheetList,
            }),
            "select" => M::Select(target(self, arg)?),
            "activate" => M::Activate(target(self, arg)?),
            "menu" => {
                let (action, spec) = arg.split_once(':').unwrap_or((arg, "set"));
                let action = sheet_set_menu_action(action)?;
                if action == A::ImportLayout {
                    self.sheet_sets.sheet_set_import_parent = Some(target(self, spec)?);
                    return Ok(UiStep::Done(Task::none()));
                }
                M::Menu(target(self, spec)?, action)
            }
            "new" => return Ok(UiStep::Done(self.dispatch_command("NEWSHEETSET"))),
            "existing" => M::Wizard(W::Existing(arg == "1")),
            "step" => M::Wizard(W::Step(
                arg.parse().map_err(|_| failure("invalid_value", "step"))?,
            )),
            "layout" => {
                let (i, v) = index_value(arg)?;
                M::Wizard(W::LayoutOn(i, v == "1"))
            }
            "name" => M::Input(F::Name, arg.into()),
            "description" => M::Input(F::Description, arg.into()),
            "folder" => M::Input(F::Folder, arg.into()),
            "hierarchy" => M::Toggle(F::Hierarchy, arg == "1"),
            "add_folder" => {
                M::FolderPicked(F::AddFolder, Some(std::path::PathBuf::from(arg)))
            }
            "wizard_props" => M::WizardProperties,
            "row" => {
                let (i, v) = index_value(arg)?;
                M::Input(F::Row(i), v)
            }
            "prompt" => {
                let (i, v) = index_value(arg)?;
                M::Choose(F::Row(i), usize::from(v != "1"))
            }
            "template" => M::TemplatePicked(Some(std::path::PathBuf::from(arg))),
            "custom" => {
                let (i, v) = index_value(arg)?;
                M::CustomValue(i, v)
            }
            "add_custom" => M::AddCustom,
            "custom_name" => M::Input(F::CustomName, arg.into()),
            "custom_default" => M::Input(F::CustomDefault, arg.into()),
            "custom_owner" => M::Choose(F::CustomOwner, usize::from(arg == "1")),
            "add_custom_ok" => M::AddCustomOk,
            "number" => M::Input(F::Number, arg.into()),
            "title" => M::Input(F::Title, arg.into()),
            "file_name" => M::Input(F::FileName, arg.into()),
            "pick_layout" => M::Choose(
                F::Layout,
                arg.parse().map_err(|_| failure("invalid_value", "index"))?,
            ),
            "refresh" => M::Refresh,
            "open_after" => M::Toggle(F::OpenAfter, arg == "1"),
            "row_toggle" => {
                let (i, v) = index_value(arg)?;
                M::Toggle(F::Row(i), v == "1")
            }
            "publish" => M::Toggle(F::Publish, arg == "1"),
            "layout_name" => M::Input(F::LayoutName, arg.into()),
            "rename_opt" => {
                let (i, v) = index_value(arg)?;
                M::Toggle(F::RenameOption(i.min(3)), v == "1")
            }
            "import_add" => {
                M::ImportAdd(arg.split('|').map(std::path::PathBuf::from).collect())
            }
            "import_row" => {
                let (i, v) = index_value(arg)?;
                M::Toggle(F::ImportRow(i), v == "1")
            }
            "prefix" => M::Toggle(F::ImportPrefix, arg == "1"),
            "previous" => M::Previous,
            "next" => M::Next,
            "views_by_category" => M::ViewsByCategory(arg == "1"),
            "new_category" => M::NewCategory,
            "category" => M::CategoryProperties(self.sheet_view_category(arg)?),
            "remove_category" => M::CategoryRemove(self.sheet_view_category(arg)?),
            "category_block" => {
                let (i, v) = index_value(arg)?;
                M::Toggle(F::CategoryBlock(i), v == "1")
            }
            "add_location" => M::LocationPicked(Some(std::path::PathBuf::from(arg))),
            "remove_location" => M::RemoveLocation(self.sheet_location(arg)?),
            "open_drawing" => M::OpenDrawing(arg.into()),
            "toggle_drawing" => M::ToggleDrawing(arg.into()),
            "see_views" => M::SeeViews(arg.into()),
            // place=<drawing>[|<view>]
            "place" => {
                let (drawing, view) = arg
                    .split_once('|')
                    .map_or((arg, None), |(d, v)| (d, Some(v.to_string())));
                M::PlaceOnSheet(drawing.into(), view)
            }
            "view" => self.sheet_view_step(arg)?,
            "add_blocks" => M::AddBlocks,
            "block_list_select" => M::BlockListSelect(
                arg.parse().map_err(|_| failure("invalid_value", "index"))?,
            ),
            "block_list_add" => M::BlockListAdd,
            "block_list_delete" => M::BlockListDelete,
            "select_block_file" => {
                M::SelectBlockPicked(Some(std::path::PathBuf::from(arg)))
            }
            "select_block_whole" => M::SelectBlockWhole(arg == "1"),
            "select_block_check" => {
                let (i, v) = index_value(arg)?;
                M::SelectBlockCheck(i, v == "1")
            }
            "ok" => M::Ok,
            "cancel" => M::Cancel,
            _ => return Err(failure("invalid_value", "Unknown sheet set action")),
        }))))
    }

    /// The resource drawing location of the open sheet set at the folder `path`.
    fn sheet_location(&self, path: &str) -> Result<String, Value> {
        self
            .sheet_sets.sheet_set
            .locations
            .iter()
            .find(|(_, folder, _)| {
                document::sheet_set::path_key(folder)
                    == document::sheet_set::path_key(path)
            })
            .map(|(id, _, _)| id.clone())
            .ok_or_else(|| failure("invalid_value", "No such location"))
    }

    /// The view category of the open sheet set named `name`.
    fn sheet_view_category(&self, name: &str) -> Result<String, Value> {
        self.sheet_sets.sheet_set
            .db()
            .and_then(|db| {
                db.view_categories()
                    .iter()
                    .find(|c| c.prop("Name") == Some(name))
                    .map(|c| c.id().to_string())
            })
            .ok_or_else(|| failure("invalid_value", "No such view category"))
    }

    /// `view=<view title or number - title>:<display|rename|label|category=<name>|callout=<block>>`
    fn sheet_view_step(&self, arg: &str) -> Result<crate::ui::window::sheet_set::SheetSetMsg, Value> {
        use crate::ui::window::sheet_set::{SheetSetMsg as M, ViewAction as VA};
        let (spec, action) = arg
            .rsplit_once(':')
            .ok_or_else(|| failure("invalid_value", "view=<view>:<action>"))?;
        let db = self
            .sheet_sets.sheet_set
            .db()
            .ok_or_else(|| failure("invalid_state", "No sheet set"))?;
        let view = db
            .sheets()
            .into_iter()
            .flat_map(|s| db.sheet_views(s))
            .find(|v| {
                document::sheet_set::number_and_title(v) == spec
                    || v.prop("Title") == Some(spec)
            })
            .map(|v| v.id().to_string())
            .ok_or_else(|| failure("invalid_value", "No such sheet view"))?;
        let (verb, name) = action.split_once('=').unwrap_or((action, ""));
        let a = match verb {
            "display" => VA::Display,
            "rename" => VA::Rename,
            "label" => VA::Label,
            "category" => VA::Category(
                db.view_categories()
                    .iter()
                    .find(|c| c.prop("Name") == Some(name))
                    .map(|c| c.id().to_string())
                    .ok_or_else(|| {
                        failure("invalid_value", "No such view category")
                    })?,
            ),
            "callout" => VA::Callout(
                db.callout_blocks()
                    .iter()
                    .find(|b| b.prop("Name") == Some(name))
                    .map(|b| b.id().to_string())
                    .ok_or_else(|| {
                        failure("invalid_value", "No such callout block")
                    })?,
            ),
            _ => {
                return Err(failure(
                    "invalid_value",
                    "display|rename|label|category=|callout=",
                ))
            }
        };
        Ok(M::ViewMenu(view, a))
    }

    /// The Print All (PUBLISH) window: "open", "pdf=<path>" (the PDF
    /// button with its file already picked), "print" or "close". Both
    /// outputs run the DXEVAL publish check first.
    /// "page=<layout>:<paper>[:portrait|landscape]" picks the paper of
    /// one layout, by its label or media name.
    fn ui_print_all(&mut self, req: &Value) -> Result<UiStep, Value> {
        let spec = string(req, "value")?;
        let open = self.focus_dialog(crate::app::ModalKind::PrintAll);
        Ok(UiStep::Send(Box::new(match spec.split_once('=') {
            _ if spec == "open" => Message::Print(PrintMsg::AllOpen),
            _ if !open => {
                return Err(failure("no_dialog", "The Print All window is not open"));
            }
            Some(("pdf", path)) if !path.is_empty() => {
                Message::Print(PrintMsg::AllPdfTo(std::path::PathBuf::from(path)))
            }
            Some(("page", page)) => {
                let mut parts = page.split(':');
                let name = parts.next().unwrap_or_default();
                let layout = sheets::canonical_layout_name(&self.tabs[self.active_tab].scene, name)?;
                let wanted = parts.next().unwrap_or_default().trim();
                let paper = crate::io::paper_catalog::catalog()
                    .iter()
                    .find(|paper| paper.label.eq_ignore_ascii_case(wanted))
                    .cloned()
                    .or_else(|| crate::io::paper_catalog::resolve(wanted))
                    .ok_or_else(|| failure("invalid_value", spec))?;
                let landscape = match parts.next().map(str::to_ascii_lowercase).as_deref() {
                    None => None,
                    Some("landscape") => Some(true),
                    Some("portrait") => Some(false),
                    Some(_) => return Err(failure("invalid_value", spec)),
                };
                let choice = crate::ui::window::print_all::SetupChoice::Paper(
                    paper.canonical.into_owned(),
                );
                let pick = Task::done(Message::Print(PrintMsg::AllSetup(layout.clone(), choice)));
                return Ok(UiStep::Done(match landscape {
                    Some(on) => pick.chain(Task::done(Message::Print(
                        PrintMsg::AllOrientation(layout, on),
                    ))),
                    None => pick,
                }));
            }
            _ if spec == "print" => Message::Print(PrintMsg::AllPrint),
            _ if spec == "close" => Message::CloseModal,
            _ => return Err(failure("invalid_value", spec)),
        })))
    }
}

/// An entry of the sheet set's right-click menu, by its short name.
fn sheet_set_menu_action(name: &str) -> Result<crate::ui::window::sheet_set::MenuAction, Value> {
    use crate::ui::window::sheet_set::MenuAction as A;
    Ok(match name {
        "open" => A::Open,
        "new_sheet" => A::NewSheet,
        "new_subset" => A::NewSubset,
        "import" => A::ImportLayout,
        "rename" => A::Rename,
        "remove" => A::Remove,
        "properties" => A::Properties,
        "close" => A::Close,
        _ => return Err(failure("invalid_value", "Unknown sheet set menu action")),
    })
}
