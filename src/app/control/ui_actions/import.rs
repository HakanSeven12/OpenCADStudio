//! The windows of the file import commands and the PDF settings.

use super::*;

impl OpenCADStudio {
    /// The step of the action `name`, or `None` when it is not one of these.
    pub(super) fn ui_import_action(&mut self, name: &str, req: &Value) -> Result<Option<UiStep>, Value> {
        let msg = match name {
            // Underlay Layers: switch a layer of the shown underlay.
            "pdf_layer_toggle" => {
                Message::PdfDialog(crate::ui::window::pdf_dialogs::PdfDialogMsg::LayersToggle(
                    string(req, "value")?.into(),
                ))
            }
            "pdf_page_select" => return self.ui_pdf_page_select(req).map(Some),
            "pdf_password_dialog" => self.ui_pdf_password_dialog(req)?,
            // The file the next PDF import picker returns, without showing
            // it (value: the path).
            "pdf_import_pick" => {
                crate::sys::set_pdf_import_pick(string(req, "value")?.into());
                return Ok(Some(UiStep::Done(Task::none())));
            }
            "pdf_import_dialog" => return self.ui_pdf_import_dialog(req).map(Some),
            "import_file_dialog" => return self.ui_import_file_dialog(req).map(Some),
            "tds_import_dialog" => return self.ui_tds_import_dialog(req).map(Some),
            "tds_material_dialog" => return self.ui_tds_material_dialog(req).map(Some),
            "tds_map_dialog" => self.ui_tds_map_dialog(req)?,
            "dgn_import_dialog" => return self.ui_dgn_import_dialog(req).map(Some),
            "pdf_shx_settings" => return self.ui_pdf_shx_settings(req).map(Some),
            "pdf_dialog_ok" => self.ui_pdf_dialog_ok()?,
            "ifc_plan" => return self.ui_ifc_plan(req).map(Some),
            _ => return Ok(None),
        };
        Ok(Some(UiStep::Send(Box::new(msg))))
    }

    /// Attach dialog: choose pages by index ("0,2").
    fn ui_pdf_page_select(&mut self, req: &Value) -> Result<UiStep, Value> {
        let pages: Vec<usize> = string(req, "value")?
            .split(',')
            .filter_map(|p| p.trim().parse().ok())
            .collect();
        let Some(state) = self.pdf_dialogs.pdf_attach.as_mut() else {
            return Err(failure("no_dialog", "The Attach dialog is not open"));
        };
        state.selected = pages;
        Ok(UiStep::Done(Task::none()))
    }

    /// The Password Protected PDF window, one field per call:
    /// "password=<text>", "show=0|1", "remember=0|1", "ok", "cancel" or
    /// "help".
    fn ui_pdf_password_dialog(&mut self, req: &Value) -> Result<Message, Value> {
        use crate::ui::window::pdf_password_dialog::PdfPasswordMsg as P;
        if !self.focus_dialog(crate::app::ModalKind::PdfPassword) {
            return Err(failure(
                "no_dialog",
                "The Password Protected PDF window is not open",
            ));
        }
        let spec = string(req, "value")?;
        let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
        let flag = || match value {
            "1" => Ok(true),
            "0" => Ok(false),
            _ => Err(failure("invalid_value", spec)),
        };
        Ok(if key == "cancel" {
            Message::CloseModal
        } else {
            Message::PdfPassword(match key {
                "password" => P::Input(value.to_string()),
                "show" => P::Show(flag()?),
                "remember" => P::Remember(flag()?),
                "ok" => P::Ok,
                "help" => P::Help,
                _ => {
                    return Err(failure(
                        "invalid_value",
                        "Unknown Password Protected PDF field",
                    ))
                }
            })
        })
    }

    /// The Import PDF window, one field per call: "page=<n>" (1-based),
    /// "on_screen=0|1" (insertion point asked after OK), "scale=<value>",
    /// "rotation=0|90|180|270", "ok" or "cancel".
    fn ui_pdf_import_dialog(&mut self, req: &Value) -> Result<UiStep, Value> {
        use crate::ui::window::pdf_dialogs::{PdfDialogMsg as P, RotationChoice};
        if !self.focus_dialog(crate::app::ModalKind::PdfImportFile) {
            return Err(failure("no_dialog", "The Import PDF window is not open"));
        }
        let spec = string(req, "value")?;
        let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
        let bad = || failure("invalid_value", spec);
        if key == "cancel" {
            return Ok(UiStep::Done(self.update(Message::CloseModal)));
        }
        Ok(UiStep::Send(Box::new(Message::PdfDialog(match key {
            "ok" => P::ImportOk,
            "page" => P::ImportPageText(value.to_string()),
            "on_screen" => P::ImportInsertOnScreen(value == "1"),
            "scale" => P::ImportScale(value.to_string()),
            "rotation" => P::ImportRotation(
                RotationChoice::ALL
                    .into_iter()
                    .find(|r| value.trim().parse() == Ok(r.0))
                    .ok_or_else(bad)?,
            ),
            _ => return Err(bad()),
        }))))
    }

    /// The Import File window, one field per call: "path=<file>",
    /// "format=<index or name>", "search=<text>", "filter=all|supported",
    /// "recent=<n>", "ok" or "cancel".
    fn ui_import_file_dialog(&mut self, req: &Value) -> Result<UiStep, Value> {
        use crate::ui::window::import_dialogs::{ImportDialogMsg as I, FORMATS};
        if !self.focus_dialog(crate::app::ModalKind::ImportFile) {
            return Err(failure("no_dialog", "The Import File window is not open"));
        }
        let spec = string(req, "value")?;
        let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
        let bad = || failure("invalid_value", spec);
        if key == "cancel" {
            return Ok(UiStep::Done(self.update(Message::CloseModal)));
        }
        Ok(UiStep::Send(Box::new(Message::ImportDialog(match key {
            "ok" => I::ImportOk,
            "path" => I::Path(value.to_string()),
            "search" => I::Search(value.to_string()),
            "filter" => I::OnlySupported(match value {
                "all" => false,
                "supported" => true,
                _ => return Err(bad()),
            }),
            "recent" => I::Recent(value.trim().parse().map_err(|_| bad())?),
            "format" => I::Format(match value.trim().parse::<usize>() {
                Ok(k) if k < FORMATS.len() => k,
                _ => FORMATS
                    .iter()
                    .position(|f| f.name.eq_ignore_ascii_case(value.trim()))
                    .ok_or_else(bad)?,
            }),
            _ => return Err(bad()),
        }))))
    }

    /// The 3D Studio Import window, one field per call: "check=<name>"
    /// and "uncheck=<name>" (the object's name, or "Global Settings"),
    /// "all", "clear", "filter=all|mesh|light|camera|general",
    /// "search=<text>", "layers=object|material|color|single",
    /// "multi=ask|split|first|none", "path=<file>" (as Change… picks
    /// it), "ok" or "cancel".
    fn ui_tds_import_dialog(&mut self, req: &Value) -> Result<UiStep, Value> {
        use crate::ui::window::import_dialogs::ImportDialogMsg as I;
        if !self.focus_dialog(crate::app::ModalKind::TdsImport) {
            return Err(failure(
                "no_dialog",
                "The 3D Studio Import window is not open",
            ));
        }
        let spec = string(req, "value")?;
        let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
        let bad = || failure("invalid_value", spec);
        if key == "cancel" {
            return Ok(UiStep::Done(self.update(Message::CloseModal)));
        }
        let pick =
            |options: &[&str]| options.iter().position(|o| *o == value).ok_or_else(bad);
        Ok(UiStep::Send(Box::new(Message::ImportDialog(match key {
            "ok" => I::TdsOk,
            "all" => I::TdsAll,
            "clear" => I::TdsClear,
            "check" | "uncheck" => {
                let k = self
                    .dialogs.import_dialogs
                    .tds
                    .as_ref()
                    .and_then(|s| {
                        s.objects
                            .iter()
                            .position(|(name, _, _)| name.eq_ignore_ascii_case(value))
                    })
                    .ok_or_else(bad)?;
                I::TdsCheck(k, key == "check")
            }
            "filter" => I::TdsFilter(pick(&["all", "mesh", "light", "camera", "general"])?),
            "search" => I::TdsSearch(value.to_string()),
            "layers" => I::TdsLayers(pick(&["object", "material", "color", "single"])?),
            "multi" => I::TdsMulti(pick(&["ask", "split", "first", "none"])?),
            "path" => I::TdsPicked(Some(value.to_string())),
            _ => return Err(bad()),
        }))))
    }

    /// The multiple-material mesh window of a 3D Studio import, one
    /// field per call: "split", "first", "select",
    /// "material=<name>" ("material=" for no material; selects the
    /// choice too), "remember=on|off", "apply" or "cancel".
    fn ui_tds_material_dialog(&mut self, req: &Value) -> Result<UiStep, Value> {
        use crate::ui::window::import_dialogs::ImportDialogMsg as I;
        if !self.focus_dialog(crate::app::ModalKind::TdsMaterial) {
            return Err(failure(
                "no_dialog",
                "The multiple-material window is not open",
            ));
        }
        let spec = string(req, "value")?;
        let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
        let bad = || failure("invalid_value", spec);
        Ok(UiStep::Send(Box::new(Message::ImportDialog(match key {
            "split" => I::TdsMatChoice(0),
            "first" => I::TdsMatChoice(1),
            "select" => I::TdsMatChoice(2),
            "material" => {
                let k = if value.is_empty() {
                    0
                } else {
                    self.dialogs.import_dialogs
                        .tds_material
                        .as_ref()
                        .and_then(|s| s.queue.first())
                        .and_then(|(_, m)| {
                            m.iter()
                                .position(|(name, _)| name.eq_ignore_ascii_case(value))
                        })
                        .map(|k| k + 1)
                        .ok_or_else(bad)?
                };
                I::TdsMatPick(k)
            }
            "remember" => I::TdsMatRemember(match value {
                "on" | "1" | "true" => true,
                "off" | "0" | "false" => false,
                _ => return Err(bad()),
            }),
            "apply" | "ok" => I::TdsMatApply,
            "cancel" => return Ok(UiStep::Done(self.update(Message::CloseModal))),
            _ => return Err(bad()),
        }))))
    }

    /// The missing texture map window of a 3D Studio import: "ok"
    /// (or "close") dismisses the shown map; the next one follows.
    fn ui_tds_map_dialog(&mut self, req: &Value) -> Result<Message, Value> {
        if !self.focus_dialog(crate::app::ModalKind::TdsMissingMap) {
            return Err(failure(
                "no_dialog",
                "The missing texture map window is not open",
            ));
        }
        let spec = string(req, "value")?;
        Ok(match spec {
            "ok" | "close" => Message::CloseModal,
            _ => return Err(failure("invalid_value", spec)),
        })
    }

    /// The DGN Import window, one field per call: "path=<file>" (as
    /// Change… picks it), "model=<n>", "target=new|current",
    /// "conflict=prefix|ignore", "units=master|sub", "explode=on|off",
    /// "references=translate|ignore|underlay", "existing=prompt|overwrite|keep",
    /// "mapping=layer|linetype|lineweight|color", "ok" or "cancel".
    fn ui_dgn_import_dialog(&mut self, req: &Value) -> Result<UiStep, Value> {
        use crate::ui::window::import_dialogs::ImportDialogMsg as I;
        if !self.focus_dialog(crate::app::ModalKind::DgnImport) {
            return Err(failure("no_dialog", "The DGN Import window is not open"));
        }
        let spec = string(req, "value")?;
        let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
        let bad = || failure("invalid_value", spec);
        let on = |v: &str| match v {
            "on" | "1" | "true" => Ok(true),
            "off" | "0" | "false" => Ok(false),
            _ => Err(bad()),
        };
        if key == "cancel" {
            return Ok(UiStep::Done(self.update(Message::CloseModal)));
        }
        Ok(UiStep::Send(Box::new(Message::ImportDialog(match key {
            "ok" => I::DgnOk,
            "path" => I::DgnPicked(Some(value.to_string())),
            "model" => I::DgnModel(value.trim().parse().map_err(|_| bad())?),
            "target" => I::DgnCurrent(match value {
                "new" => false,
                "current" => true,
                _ => return Err(bad()),
            }),
            "conflict" => I::DgnPrefix(match value {
                "prefix" => true,
                "ignore" => false,
                _ => return Err(bad()),
            }),
            "units" => I::DgnSub(match value {
                "master" => false,
                "sub" => true,
                _ => return Err(bad()),
            }),
            "explode" => I::DgnExplode(on(value)?),
            // V7 text code page given as its Windows number (1252 or
            // "default" = the plain 1252 default).
            "code_page" => {
                use crate::scene::model::underlay_vector::code_page_supported;
                let page = match value {
                    "1252" | "default" | "off" | "none" => None,
                    page => match page.parse::<u16>() {
                        Ok(page) if code_page_supported(page) => Some(page),
                        _ => return Err(bad()),
                    },
                };
                I::DgnCodePage(crate::modules::insert::dgn_import::code_page_label(page))
            }
            "references" => I::DgnReferences(match value {
                "translate" => crate::modules::insert::dgn_import::ReferenceMode::Translate,
                "ignore" => crate::modules::insert::dgn_import::ReferenceMode::Ignore,
                "underlay" => crate::modules::insert::dgn_import::ReferenceMode::Underlay,
                _ => return Err(bad()),
            }),
            "existing" => I::DgnExisting(match value {
                "prompt" => crate::modules::insert::dgn_import::ExistingReference::Prompt,
                "overwrite" => {
                    crate::modules::insert::dgn_import::ExistingReference::Overwrite
                }
                "keep" => crate::modules::insert::dgn_import::ExistingReference::Keep,
                _ => return Err(bad()),
            }),
            "mapping" => I::DgnMappingTab(match value {
                "layer" => 0,
                "linetype" => 1,
                "lineweight" => 2,
                "color" => 3,
                _ => return Err(bad()),
            }),
            _ => return Err(bad()),
        }))))
    }

    /// The PDF Text Recognition Settings dialog, one edit per call:
    /// "select=<n>", "toggle=<n>,0|1", "up", "down", "remove",
    /// "add=<path to .shx>", "move=<from>,<to>" (dragging a row),
    /// "threshold=<1-100>", "threshold_text=<typed>", "step=+1|-1",
    /// "layer=current|geometry", "best=0|1", "sample=<text>",
    /// "defaults", "apply" or "cancel" (rows count from 0).
    fn ui_pdf_shx_settings(&mut self, req: &Value) -> Result<UiStep, Value> {
        use crate::ui::window::pdf_shx_dialog::ShxDialogMsg as S;
        if !self.focus_dialog(crate::app::ModalKind::PdfShxSettings) {
            return Err(failure(
                "no_dialog",
                "The PDF Text Recognition Settings dialog is not open",
            ));
        }
        let spec = string(req, "value")?;
        let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
        let bad = || failure("invalid_value", spec);
        let index = |v: &str| v.trim().parse::<usize>().map_err(|_| bad());
        let flag = |v: &str| match v.trim() {
            "1" => Ok(true),
            "0" => Ok(false),
            _ => Err(bad()),
        };
        Ok(UiStep::Send(Box::new(match key {
            "cancel" => Message::CloseModal,
            "move" => {
                let (from, to) = value.split_once(',').ok_or_else(bad)?;
                let (from, to) = (index(from)?, index(to)?);
                return Ok(UiStep::Done(Task::batch([
                    self.update(Message::PdfShxDialog(S::DragStart(from))),
                    self.update(Message::PdfShxDialog(S::DragDrop(to))),
                ])));
            }
            _ => Message::PdfShxDialog(match key {
                "apply" => S::Apply,
                "defaults" => S::Defaults,
                "up" => S::Up,
                "down" => S::Down,
                "remove" => S::Remove,
                "select" => S::Select(index(value)?),
                "toggle" => {
                    let (row, on) = value.split_once(',').ok_or_else(bad)?;
                    S::Toggle(index(row)?, flag(on)?)
                }
                "add" => S::Added(Some(std::path::PathBuf::from(value.trim()))),
                "threshold" => S::Threshold(
                    value
                        .trim()
                        .parse::<u8>()
                        .ok()
                        .filter(|v| (1..=100).contains(v))
                        .ok_or_else(bad)?,
                ),
                "threshold_text" => S::ThresholdText(value.to_string()),
                "step" => S::Step(value.trim().parse::<i8>().map_err(|_| bad())?),
                "layer" => match value.trim() {
                    "current" => S::CurrentLayer(true),
                    "geometry" => S::CurrentLayer(false),
                    _ => return Err(bad()),
                },
                "best" => S::BestFont(flag(value)?),
                "sample" => S::Sample(value.to_string()),
                _ => return Err(bad()),
            }),
        })))
    }

    /// The open PDF dialog's OK button.
    fn ui_pdf_dialog_ok(&mut self) -> Result<Message, Value> {
        use crate::ui::window::pdf_dialogs::PdfDialogMsg;
        Ok(Message::PdfDialog(match self.active_modal {
            Some(crate::app::ModalKind::PdfAttach) => PdfDialogMsg::AttachOk,
            Some(crate::app::ModalKind::PointCloudAttach) => PdfDialogMsg::CloudOk,
            Some(crate::app::ModalKind::PointCloudColorMap) => PdfDialogMsg::MapOk,
            Some(crate::app::ModalKind::PcSection) => PdfDialogMsg::SecCreate,
            Some(crate::app::ModalKind::UnderlayLayers) => PdfDialogMsg::LayersOk,
            Some(crate::app::ModalKind::PdfImportSettings) => PdfDialogMsg::SettingsOk,
            Some(crate::app::ModalKind::PdfImportFile) => PdfDialogMsg::ImportOk,
            _ => return Err(failure("no_dialog", "No PDF dialog is open")),
        }))
    }

    /// Fill the IFC plan settings: `storey` (its name, GlobalId or
    /// 0-based index), `height` and `depth` as typed lengths. Any field
    /// left out keeps its value; `dialog_ok` then imports.
    fn ui_ifc_plan(&mut self, req: &Value) -> Result<UiStep, Value> {
        if !self.focus_dialog(crate::app::ModalKind::IfcPlan) {
            return Err(failure("no_dialog", "The IFC plan settings are not open"));
        }
        let Some(state) = self.dialogs.import_dialogs.ifc_plan.as_mut() else {
            return Err(failure("no_dialog", "The IFC plan settings are not open"));
        };
        if state.pending {
            return Err(failure("busy", "The IFC file is still being read"));
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(kind) = req.get("view_kind").and_then(Value::as_str) {
            let next = match kind {
                "plan" => None,
                "section" | "elevation" => Some(crate::ifc_plan::preview::Vertical {
                    angle: req.get("angle").and_then(Value::as_f64).unwrap_or(0.0),
                    reversed: req
                        .get("reversed")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                    elevation: kind == "elevation",
                }),
                _ => return Err(failure("bad_argument", "Unknown IFC view")),
            };
            state.angle_text = next.map(|v| v.angle).unwrap_or_default().to_string();
            state.direction(next);
        }
        if state.vertical.is_some_and(|v| v.elevation) && req.get("height").is_some() {
            return Err(failure("bad_argument", "Elevation plane is automatic"));
        }
        if let Some(wanted) = req.get("storey").filter(|v| !v.is_null()) {
            let storeys = state.model.as_ref().map_or(&[][..], |m| &m.storeys[..]);
            let index = match wanted {
                Value::Number(n) => n.as_u64().map(|n| n as usize),
                Value::String(s) => storeys
                    .iter()
                    .position(|st| st.global_id.as_deref() == Some(s.as_str()))
                    .or_else(|| storeys.iter().position(|st| st.name == *s))
                    .or_else(|| s.parse().ok()),
                _ => None,
            };
            let Some(choice) = index.and_then(|i| state.choices.get(i)).cloned() else {
                return Err(failure("unknown_storey", "storey names no storey of the file"));
            };
            state.selected = Some(choice);
        }
        use crate::ifc_plan::layers::LayerMode;
        use crate::ui::window::ifc_plan::{Location, Output, Setting};
        if let Some(v) = req.get("output").and_then(Value::as_str) {
            state.change(Setting::Output(match v {
                "lines" => Output::Lines,
                "block" => Output::Block,
                "xref" => Output::Xref,
                _ => return Err(failure("bad_argument", "Unknown IFC output")),
            }));
        }
        if let Some(v) = req.get("layers").and_then(Value::as_str) {
            state.change(Setting::Layers(match v {
                "standard" => LayerMode::Standard,
                "object" => LayerMode::Object,
                "current" => LayerMode::Current,
                _ => return Err(failure("bad_argument", "Unknown IFC layer mode")),
            }));
        }
        if let Some(v) = req.get("placement").and_then(Value::as_str) {
            state.change(Setting::Location(match v {
                "origin" => Location::Origin,
                "pick" => Location::Pick,
                "xy" => Location::Coordinates,
                _ => return Err(failure("bad_argument", "Unknown IFC placement")),
            }));
        }
        for (key, field) in [
            ("height", &mut state.height),
            ("depth", &mut state.depth),
            ("x", &mut state.options.x),
            ("y", &mut state.options.y),
            ("rotation", &mut state.options.rotation),
        ] {
            match req.get(key) {
                Some(Value::String(s)) => *field = s.clone(),
                Some(Value::Number(n)) => *field = n.to_string(),
                _ => {}
            }
        }
        use crate::ui::window::ifc_plan::preview::{Change, Event};
        let change = if req.get("dragging").and_then(Value::as_bool) == Some(true) {
            Change::Drag
        } else {
            Change::Release
        };
        Ok(UiStep::Done(self.refresh_ifc_preview(Event::Refresh(change))))
    }
}
