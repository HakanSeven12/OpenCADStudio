//! Surfaces, parcels, feature lines, traverses and points.

use super::*;

impl OpenCADStudio {
    /// The step of the action `name`, or `None` when it is not one of these.
    pub(super) fn ui_survey_action(&mut self, name: &str, req: &Value) -> Result<Option<UiStep>, Value> {
        let msg = match name {
            "surface_dialog" => return self.ui_surface_dialog(req).map(Some),
            "parcel_dialog" => return self.ui_parcel_dialog(req).map(Some),
            "surface_detail_dialog" => self.ui_surface_detail_dialog(req)?,
            "surface_list_dialog" => self.ui_surface_list_dialog(req)?,
            "traverse_editor" => self.ui_traverse_editor(req)?,
            "traverse_adjust" => self.ui_traverse_adjust(req)?,
            "points_pallet" => self.ui_points_pallet(req)?,
            "points_settings" => self.ui_points_settings(req)?,
            "points_tool_dialog" => self.ui_points_tool_dialog(req)?,
            _ => return Ok(None),
        };
        Ok(Some(UiStep::Send(Box::new(msg))))
    }

    /// The Surfaces menu's windows, one "key=value" per call. Create
    /// Surface: "type=tin|grid|grid_volume|tin_volume", "name_open",
    /// "name=<template>", "insert_counter", "number_style=<k>",
    /// "start=", "increment=", "name_ok", "name_cancel",
    /// "description=", "style=<name>", "material=<name>",
    /// "layer_open", "modifier=none|prefix|suffix",
    /// "modifier_value=", "layer_list", "layer_pick=<name>",
    /// "layer_new=<name>", "layer_list_ok", "layer_list_cancel",
    /// "layer_ok", "layer_cancel", "grid_x=", "grid_y=",
    /// "orientation=", "base=<surface>", "comparison=<surface>",
    /// "cut=", "fill=", "ok"; from a point cloud also "cloud_add",
    /// "area_add", "row=<k>", "row_remove", "distance=<k>:<d>".
    /// Select Grading Group: "site=<name>",
    /// "group=<name>", "description=", "ok". Create Corridor
    /// Surfaces: "pick=<k>:0|1", "select_all=on|off" (or "all="),
    /// "filter=all|selected", "search=", "style=<k>:<style>",
    /// "material=<k>:<material>", "bulk_style=", "bulk_material=",
    /// "ok". Create
    /// Cropped Surface:
    /// "source=<surface>", "area" (the pick), "target=new|open|existing",
    /// "template=", "existing_path=", "open=<drawing>",
    /// "new_name=", "new_description=", "style=", "layer=",
    /// "layer_open", "layer_source=source|target", "layer_pick=",
    /// "layer_new=", "layer_list_ok", "layer_list_cancel", "ok".
    /// "cancel" closes any of them. "dem=<path>" runs Create Surface
    /// from DEM on the file (no window).
    fn ui_surface_dialog(&mut self, req: &Value) -> Result<UiStep, Value> {
        use crate::app::ModalKind as K;
        use crate::ui::window::surface_dialogs::SurfaceDialogMsg as D;
        // Create Surface from DEM with the file given (no window).
        if let Some(path) = string(req, "value")?.strip_prefix("dem=") {
            return Ok(UiStep::Done(self.on_surface_dialog(D::DemFile(path.into()))));
        }
        // The Grading menu's windows: Create Grading Group ("name=",
        // "name_open", "number_style=", "start=", "increment=",
        // "description=", "auto_surface=on|off", "use_group_name=",
        // "style=", "spacing=", "angle=", "base_surface=on|off",
        // "base=<surface>"), Select Grading Group ("site=",
        // "group=", "create_group"), Select Surface ("surface="),
        // Grading layer ("layer=", "layer_open"), Select a Criteria
        // Set ("set="), the infills' Grading Style ("style=",
        // "style_menu=on|off", "style_new|copy|edit|pick"),
        // Grading Criteria ("name=", "description="),
        // Auto-Balance Volumes ("required="); "ok", "cancel".
        if let Some(task) = self.grading_pallet_step(string(req, "value")?)? {
            return Ok(UiStep::Done(task));
        }
        if self.active_modal == Some(K::Grading) || self.focus_dialog(K::Grading) {
            let spec = string(req, "value")?;
            let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
            let message = self.grading_automation(key, value).ok_or_else(|| failure("invalid_value", spec))?;
            return Ok(UiStep::Done(self.update(message)));
        }
        let kind = [K::CreateSurface, K::GradingGroupSelect, K::CorridorSurfaces, K::CropSurface]
            .into_iter()
            .find(|k| self.active_modal == Some(*k) || self.focus_dialog(*k))
            .ok_or_else(|| failure("no_dialog", "No Surfaces menu window is open"))?;
        let spec = string(req, "value")?;
        let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
        let bad = || failure("invalid_value", spec);
        Ok(UiStep::Send(Box::new(if key == "cancel" {
            Message::CloseModal
        } else {
            Message::SurfaceDialog(match (kind, key) {
                (K::CreateSurface, _) => self.create_surface_step(key, value).ok_or_else(bad)?,
                (K::GradingGroupSelect, "site") => D::GradingSite(value.into()),
                (K::GradingGroupSelect, "group") => D::GradingGroup(value.into()),
                (K::GradingGroupSelect, "description") => D::GradingDescription(value.into()),
                (K::GradingGroupSelect, "ok") => D::GradingOk,
                (K::CorridorSurfaces, "pick") => {
                    let (k, on) = value.split_once(':').ok_or_else(bad)?;
                    D::CorridorPick(k.parse().map_err(|_| bad())?, on == "1" || on == "on")
                }
                (K::CorridorSurfaces, "all") | (K::CorridorSurfaces, "select_all") => D::CorridorAll(value != "off"),
                (K::CorridorSurfaces, "filter") => D::CorridorFilter(match value {
                    "all" => false,
                    "selected" => true,
                    _ => return Err(bad()),
                }),
                (K::CorridorSurfaces, "search") => D::CorridorSearch(value.into()),
                (K::CorridorSurfaces, "bulk_style") => D::CorridorBulkStyle(value.into()),
                (K::CorridorSurfaces, "bulk_material") => D::CorridorBulkMaterial(value.into()),
                (K::CorridorSurfaces, "style") | (K::CorridorSurfaces, "material") => {
                    let (k, v) = value.split_once(':').ok_or_else(bad)?;
                    let k = k.parse().map_err(|_| bad())?;
                    match key {
                        "style" => D::CorridorStyle(k, v.into()),
                        _ => D::CorridorMaterial(k, v.into()),
                    }
                }
                (K::CorridorSurfaces, "ok") => D::CorridorOk,
                (K::CropSurface, "source") => D::CropSource(value.into()),
                (K::CropSurface, "area") => D::CropArea,
                (K::CropSurface, "target") => D::CropTarget(match value {
                    "new" => crate::ui::window::surface_dialogs::CropTarget::NewDrawing,
                    "open" => crate::ui::window::surface_dialogs::CropTarget::OpenDrawing,
                    "existing" => crate::ui::window::surface_dialogs::CropTarget::ExistingDrawing,
                    _ => return Err(bad()),
                }),
                (K::CropSurface, "template") => D::CropTemplate(value.into()),
                (K::CropSurface, "existing_path") => D::CropExistingPath(value.into()),
                (K::CropSurface, "open") => D::CropOpen(value.into()),
                (K::CropSurface, "new_name") => D::CropName(value.into()),
                (K::CropSurface, "new_description") => D::CropDescription(value.into()),
                (K::CropSurface, "style") => D::CropStyle(value.into()),
                (K::CropSurface, "layer") => D::CropLayer(value.into()),
                (K::CropSurface, "layer_open") => D::CropLayerOpen,
                (K::CropSurface, "layer_source") => D::CropLayerSource(value == "source"),
                (K::CropSurface, "layer_pick") => {
                    let k = self
                        .dialogs.surface_dialogs
                        .crop
                        .as_ref()
                        .and_then(|c| c.layer_list.as_ref())
                        .and_then(|l| l.layers.iter().position(|x| x.0.eq_ignore_ascii_case(value)));
                    D::LayerPick(k.ok_or_else(bad)?)
                }
                (K::CropSurface, "layer_new") => {
                    let _ = self.on_surface_dialog(D::LayerNewName(value.into()));
                    D::LayerNew
                }
                (K::CropSurface, "layer_list_ok") => D::LayerListOk,
                (K::CropSurface, "layer_list_cancel") => D::LayerListCancel,
                (K::CropSurface, "ok") => D::CropOk,
                _ => return Err(bad()),
            })
        })))
    }

    /// The Create Gradings pallet: "tool=<CREATE|EDIT|...>" presses a
    /// button by its id ("EXPAND" folds the criteria), "tool_fold=<n>"
    /// folds group n of its commands; its style lists (0: style, 1: cut, 2:
    /// fill): "tool_style_menu=<k>" (empty closes), "tool_style=<k>=<name>",
    /// "tool_style_act=<k>=new|copy|edit|pick".
    /// `None` when `spec` is for a window.
    fn grading_pallet_step(&mut self, spec: &str) -> Result<Option<Task<Message>>, Value> {
        use crate::ui::window::grading_dialogs::GradingDialogMsg;
        if let Some(id) = spec.strip_prefix("tool=") {
            let id = id.to_owned();
            return Ok(Some(self.grading_button(&id)));
        }
        if let Some(k) = spec.strip_prefix("tool_fold=") {
            let k = k.parse().map_err(|_| failure("invalid_value", k))?;
            return Ok(Some(self.update(Message::GradingDialog(GradingDialogMsg::ToolFold(k)))));
        }
        if let Some((k, act)) = spec.strip_prefix("tool_style_act=").and_then(|s| s.split_once('=')) {
            use crate::ui::window::grading_dialogs::StyleAct as A;
            let act = match act {
                "new" => A::New,
                "copy" => A::Copy,
                "edit" => A::Edit,
                "pick" => A::Pick,
                _ => return Err(failure("invalid_value", act)),
            };
            let k = k.parse().map_err(|_| failure("invalid_value", k))?;
            return Ok(Some(self.update(Message::GradingDialog(GradingDialogMsg::ToolStyleAct(k, act)))));
        }
        if let Some(k) = spec.strip_prefix("tool_style_menu=") {
            return Ok(Some(self.update(Message::GradingDialog(GradingDialogMsg::ToolStyleMenu(k.parse().ok())))));
        }
        if let Some((k, name)) = spec.strip_prefix("tool_style=").and_then(|s| s.split_once('=')) {
            let k = k.parse().map_err(|_| failure("invalid_value", k))?;
            return Ok(Some(self.update(Message::GradingDialog(GradingDialogMsg::ToolStyle(k, name.into())))));
        }
        Ok(None)
    }

    /// One field or button of the Create Surface window; `None` when it has no
    /// such `key` or does not take `value`.
    fn create_surface_step(
        &mut self,
        key: &str,
        value: &str,
    ) -> Option<crate::ui::window::surface_dialogs::SurfaceDialogMsg> {
        use crate::ui::window::surface_dialogs::{Modifier, SurfaceDialogMsg as D, SurfaceKind};
        Some(match key {
            "type" => D::Kind(match value {
                "tin" => SurfaceKind::Tin,
                "grid" => SurfaceKind::Grid,
                "grid_volume" => SurfaceKind::GridVolume,
                "tin_volume" => SurfaceKind::TinVolume,
                _ => return None,
            }),
            // Create Surface from Point Cloud's selections.
            "cloud_add" => D::CloudAddCloud,
            "area_add" => D::CloudAddArea,
            "row" => D::CloudRowPick(value.parse().ok()?),
            "row_remove" => D::CloudRemove,
            "distance" => {
                let (k, d) = value.split_once(':')?;
                D::CloudDistance(k.parse().ok()?, d.into())
            }
            "name_open" => D::OpenName,
            "name" => D::NameText(value.into()),
            "insert_counter" => D::InsertCounter,
            "number_style" => D::NumberStyle(value.parse().ok()?),
            "start" => D::NameStart(value.into()),
            "increment" => D::NameIncrement(value.into()),
            "name_ok" => D::NameOk,
            "name_cancel" => D::NameCancel,
            "description" => D::Description(value.into()),
            "style" => D::Style(value.into()),
            "material" => D::Material(value.into()),
            "layer_open" => D::OpenLayer,
            "modifier" => D::LayerModifier(match value {
                "none" => Modifier::None,
                "prefix" => Modifier::Prefix,
                "suffix" => Modifier::Suffix,
                _ => return None,
            }),
            "modifier_value" => D::LayerValue(value.into()),
            "layer_list" => D::OpenLayerList,
            "layer_pick" => {
                let k = self
                    .dialogs.surface_dialogs
                    .create
                    .as_ref()
                    .and_then(|w| w.layer_step.as_ref())
                    .and_then(|s| s.list.as_ref())
                    .and_then(|l| l.layers.iter().position(|x| x.0.eq_ignore_ascii_case(value)));
                D::LayerPick(k?)
            }
            "layer_new" => {
                let _ = self.on_surface_dialog(D::LayerNewName(value.into()));
                D::LayerNew
            }
            "layer_list_ok" => D::LayerListOk,
            "layer_list_cancel" => D::LayerListCancel,
            "layer_ok" => D::LayerOk,
            "layer_cancel" => D::LayerCancel,
            "grid_x" => D::GridX(value.into()),
            "grid_y" => D::GridY(value.into()),
            "orientation" => D::Orientation(value.into()),
            "base" => D::Base(value.into()),
            "comparison" => D::Comparison(value.into()),
            "cut" => D::Cut(value.into()),
            "fill" => D::Fill(value.into()),
            "ok" => D::Ok,
            _ => return None,
        })
    }

    /// The Parcel menu: Create Parcels ("site=", "new_site",
    /// "style=", "parcel_layer=", "segment_layer=", "area_label=",
    /// "line_label=", "curve_label=", "auto_labels=on|off",
    /// "erase=on|off", "ok"), Create Right Of Way ("offset=",
    /// "boundary_radius=", "boundary_method=", "alignment_radius=",
    /// "alignment_method=", "ok") and the Create Parcels pallet
    /// ("tool=<FIXEDLINE|CURVE3|...>", "expand=<n>" folds bar n open
    /// or shut (the groups of tools, then those of parameters),
    /// "param=<k>:<value>", "undo", "redo", "pick_site", "pick_style", Site Properties: "site_tab=<k>",
    /// "site_name=", "site_description=", "site_flatten=on|off",
    /// "site_elevation=", "site_tessellation=", "site_line_layer=",
    /// "site_arc_layer=", "site_spiral_layer=", "site_next_auto=",
    /// "site_next_manual=", "site_ok", "site_cancel"). "cancel" closes the window.
    /// With a Feature Line menu window open: "site=", "new_site",
    /// "name=on|off", "style=", "style_on=on|off", "layer=",
    /// "layer_choice=named|current|entity", "erase=", "assign=",
    /// "weed=", "profile=", "profile_list", "mid_ordinate=", "spiral=", "dynamic=",
    /// "template", "template_name=", "template_ok", "assign_mode=0|2",
    /// "assign_elevation=", "assign_surface=", "assign_ok",
    /// "weed_angle=", "weed_grade=", "weed_length=", "weed_distance=",
    /// "weed_ok", "list_pick=<row>", "list_ok", "row=<k>:on|off",
    /// "row_site=<k>:<site>", "row_style=<k>:<style>", "all=on|off",
    /// "join=", "settings", "settings_ok", "extract", "ok", "cancel";
    /// Site Properties over it takes the "site_*" keys.
    fn ui_parcel_dialog(&mut self, req: &Value) -> Result<UiStep, Value> {
        use crate::ui::window::parcel_dialogs::ParcelDialogMsg as D;
        let spec = string(req, "value")?;
        let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
        let bad = || failure("invalid_value", spec);
        // The Feature Line menu's windows take the same action.
        let feature_line = [crate::app::ModalKind::FeatureLineCreate, crate::app::ModalKind::FeatureLineList, crate::app::ModalKind::FeatureLineCorridor]
            .into_iter()
            .any(|k| self.focus_dialog(k));
        if feature_line && !(key.starts_with("site_") && key != "site") {
            let message = if key == "cancel" {
                Message::CloseModal
            } else {
                Message::FeatureLineDialog(feature_line_step(key, value, spec)?)
            };
            return Ok(UiStep::Done(self.update(message)));
        }
        let palette = matches!(key, "tool" | "expand" | "param" | "undo" | "redo");
        let row = !palette && !self.focus_dialog(crate::app::ModalKind::ParcelCreate) && self.focus_dialog(crate::app::ModalKind::ParcelRow);
        let misc = !palette && !row && self.active_modal != Some(crate::app::ModalKind::ParcelCreate) && self.focus_dialog(crate::app::ModalKind::ParcelMisc);
        if !palette && !row && !misc && !feature_line && self.active_modal != Some(crate::app::ModalKind::ParcelCreate) {
            return Err(failure("no_dialog", "No Parcel menu window is open"));
        }
        Ok(UiStep::Send(Box::new(if key == "cancel" {
            Message::CloseModal
        } else {
            let on = value != "off";
            if let Some(message) = parcel_style_step(key, value, spec)? {
                return Ok(UiStep::Send(Box::new(Message::ParcelDialog(message))));
            }
            Message::ParcelDialog(match key {
                "site" => D::Site(value.into()),
                "new_site" => D::NewSite,
                "pick_site" => D::PickSite,
                "pick_style" => D::PickStyle,
                "site_tab" => D::SiteTab(value.parse().map_err(|_| bad())?),
                "site_name" => D::SiteName(value.into()),
                "site_description" => D::SiteDescription(value.into()),
                "site_flatten" => D::SiteDisplay(if on { crate::t!("Flatten to elevation") } else { crate::t!("Use elevation") }.into_owned()),
                "site_elevation" => D::SiteElevation(value.into()),
                "site_tessellation" => D::SiteTessellation(value.into()),
                "site_line_layer" => D::SiteLineLayer(value.into()),
                "site_arc_layer" => D::SiteArcLayer(value.into()),
                "site_spiral_layer" => D::SiteSpiralLayer(value.into()),
                "site_next_auto" => D::SiteNextAuto(value.into()),
                "site_next_manual" => D::SiteNextManual(value.into()),
                "site_ok" => D::SiteOk,
                "site_apply" => D::SiteApply,
                "layer_pick_open" => D::LayerPickOpen(value.parse().map_err(|_| bad())?),
                "layer_picked" => D::LayerPicked(value.into()),
                "layer_pick_cancel" => D::LayerPickCancel,
                "site_cancel" => D::SiteCancel,
                "style" => D::Style(value.into()),
                "renumber_site" => D::RenumberSite(value.into()),
                "renumber_pick_site" => D::RenumberPickSite,
                "renumber_start" => D::RenumberStart(value.into()),
                "renumber_mode" => D::RenumberMode(value == "rename"),
                "renumber_template" => D::RenumberTemplate(value == "on"),
                "rename_template" => D::RenameTemplate(value == "on"),
                "rename_name" => D::RenameName(value.into()),
                "rename_digits" => D::RenameDigits(value.parse().map_err(|_| bad())?),
                "rename_start" => D::RenameStart(value.into()),
                "rename_increment" => D::RenameIncrement(value.into()),
                "rename_counter" => D::RenameInsertCounter,
                "rename_field" => D::RenameField(value.parse().map_err(|_| bad())?),
                "renumber_increment" => D::RenumberIncrement(value.into()),
                "ok" if misc && self.dialogs.parcel_dialogs.renumber.is_some() => D::RenumberOk,
                "ok" if misc && self.dialogs.parcel_dialogs.table.is_some() => D::TableOk,
                "table_layer" => D::TableLayer(value.into()),
                "table_apply" => D::TableApply(value.parse().map_err(|_| bad())?, true),
                "table_unapply" => D::TableApply(value.parse().map_err(|_| bad())?, false),
                "table_pick" => D::TablePick,
                "table_split" => D::TableSplit(on),
                "table_rows" => D::TableRows(value.into()),
                "table_stack" => D::TableStack(value.into()),
                "table_offset" => D::TableOffset(value.into()),
                "table_tile" => D::TableAcross(value != "down"),
                "parcel_layer" => D::ParcelLayer(value.into()),
                "segment_layer" => D::SegmentLayer(value.into()),
                "area_label" => D::AreaLabel(value.into()),
                "line_label" => D::LineLabel(value.into()),
                "curve_label" => D::CurveLabel(value.into()),
                "auto_labels" => D::AutoLabels(on),
                "erase" => D::Erase(on),
                "ok" if row => D::RowOk,
                "ok" => D::Ok,
                "offset" => D::RowOffset(value.into()),
                "boundary_radius" => D::RowBoundaryRadius(value.into()),
                "boundary_method" => D::RowBoundaryMethod(value.into()),
                "alignment_radius" => D::RowAlignmentRadius(value.into()),
                "alignment_method" => D::RowAlignmentMethod(value.into()),
                "tool" => {
                    let known = ["CREATE", "FIXEDLINE", "CURVE3", "CURVE2R", "TANGENTS", "SLIDECREATE", "SLIDEEDIT", "SWINGCREATE", "SWINGEDIT", "FREEFORM", "INSERTPI", "DELETEPI", "BREAKPI", "DELETESUB", "UNION", "DISSOLVE", "PICKSUB", "SUBEDITOR"];
                    D::Tool(known.into_iter().find(|k| k.eq_ignore_ascii_case(value)).ok_or_else(bad)?)
                }
                "expand" => D::Fold(value.parse().map_err(|_| bad())?),
                "param" => {
                    let (k, v) = value.split_once(':').ok_or_else(bad)?;
                    D::Parameter(k.parse().map_err(|_| bad())?, v.into())
                }
                "undo" => D::Undo,
                "redo" => D::Redo,
                _ => return Err(bad()),
            })
        })))
    }

    /// The large-surface question: "reduce", "keep", "dont_ask=on|off".
    fn ui_surface_detail_dialog(&mut self, req: &Value) -> Result<Message, Value> {
        use crate::ui::window::surface_detail::SurfaceDetailMsg as D;
        if !self.focus_dialog(crate::app::ModalKind::SurfaceDetail) {
            return Err(failure("no_dialog", "The surface detail question is not open"));
        }
        let spec = string(req, "value")?;
        Ok(Message::SurfaceDetail(match spec {
            "reduce" => D::Reduce,
            "keep" => D::Keep,
            "dont_ask=on" => D::DontAsk(true),
            "dont_ask=off" => D::DontAsk(false),
            _ => return Err(failure("invalid_value", spec)),
        }))
    }

    /// The surface list of a Create Points > Surface command:
    /// "pick=<surface>", "pick_in_drawing", "ok", "cancel".
    fn ui_surface_list_dialog(&mut self, req: &Value) -> Result<Message, Value> {
        use crate::ui::window::surface_list::SurfaceListMsg as S;
        if !self.focus_dialog(crate::app::ModalKind::SurfaceList) {
            return Err(failure("no_dialog", "The surface list is not open"));
        }
        let spec = string(req, "value")?;
        let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
        Ok(match key {
            "pick" => {
                let names = self.surface_list.as_ref().map(|s| s.names.clone()).unwrap_or_default();
                match names.iter().position(|n| n.eq_ignore_ascii_case(value)) {
                    Some(k) => Message::SurfaceList(S::Pick(k)),
                    None => return Err(failure("invalid_value", spec)),
                }
            }
            "ok" => Message::SurfaceList(S::Ok),
            "pick_in_drawing" => Message::SurfaceList(S::FromDrawing),
            "cancel" => Message::CloseModal,
            _ => return Err(failure("invalid_value", spec)),
        })
    }

    /// The Traverse Editor pallet, one "key=value" per call: "new",
    /// "open", "load" (Load from entity), "save", "save_as",
    /// "balance", "balance_path=<file>" (its save to a new file),
    /// "balance_keep" (its save cancelled), "settings", "help", "close",
    /// "open_path=<file>",
    /// "save_path=<file>", "cell=<row>:<column>:<text>" (columns
    /// side, occupied, angle, distance, radial, radius, delta,
    /// length, name, description), "commit", "select=<row>",
    /// "side=<row>:<Point|Line|Chord Arc|Radial Arc|Side Shot>",
    /// "row=<row>:<insert_before|insert_after|delete|move_up|
    /// move_down|renumber|copy|copy_selected>",
    /// "draw=both|points|lines", "zoom=extents|row|none",
    /// "arcs=on|off", "pick=<row>", "unsaved=save|discard|cancel",
    /// "scroll_x=<px>" (the rows and headings scrolled sideways);
    /// Traverse Editor Settings: "set=<auto_scale|decimal_dms|
    /// overwrite|erase_new|erase_open|erase_load|erase_close>:on|off",
    /// "settings_ok", "settings_cancel".
    fn ui_traverse_editor(&mut self, req: &Value) -> Result<Message, Value> {
        use crate::modules::civil::traverse::{AngleFormat, Cell, Side};
        use crate::ui::traverse_editor::{DrawMode, RowAction, SettingsMsg as SM, TraverseMsg as T, UnsavedAnswer as U, ZoomMode};
        let spec = string(req, "value")?;
        let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
        let bad = || failure("invalid_value", spec);
        let on = |v: &str| matches!(v, "on" | "1" | "yes" | "true");
        let row = |v: &str| v.parse::<usize>().map_err(|_| bad());
        Ok(match key {
            "new" => Message::Traverse(T::New),
            "open" => Message::Traverse(T::Open),
            "load" => Message::Traverse(T::LoadFromEntity),
            "save" => Message::Traverse(T::Save),
            "save_as" => Message::Traverse(T::SaveAs),
            "balance" => Message::Traverse(T::Balance),
            "balance_path" => Message::Traverse(T::BalancePath(Some(value.into()))),
            "balance_keep" => Message::Traverse(T::BalancePath(None)),
            "settings" => Message::Traverse(T::Settings),
            "erase" => Message::Traverse(T::Erase),
            "help" => Message::Traverse(T::Help),
            "dock" => Message::Traverse(T::Dock(match value {
                "bottom" => true,
                "float" => false,
                _ => return Err(bad()),
            })),
            "close" => Message::Dock(crate::ui::dock::DockMsg::Close(crate::ui::dock::PanelId::TraverseEditor)),
            "open_path" => Message::Traverse(T::OpenPath(value.into())),
            "save_path" => Message::Traverse(T::SavePath(value.into())),
            "commit" => Message::Traverse(T::Commit),
            "scroll_x" => Message::Traverse(T::ScrollGrid(value.parse::<f32>().map_err(|_| bad())?)),
            "select" => Message::Traverse(T::Select(row(value)?)),
            // "focus=<row>:<cell>": the row selected and that cell open for editing.
            "focus" => {
                let (k, c) = value.split_once(':').ok_or_else(bad)?;
                let c = match c {
                    "occupied" => Cell::Occupied,
                    "angle" => Cell::Angle,
                    "distance" => Cell::Distance,
                    "radial" => Cell::Radial,
                    "radius" => Cell::Radius,
                    "delta" => Cell::Delta,
                    "length" => Cell::Length,
                    "name" => Cell::Name,
                    "description" => Cell::Description,
                    _ => return Err(bad()),
                };
                Message::Traverse(T::Focus(row(k)?, c))
            }
            "pick" => Message::Traverse(T::PickPoint(row(value)?)),
            "cell" => {
                let mut it = value.splitn(3, ':');
                let k = row(it.next().unwrap_or(""))?;
                let c = match it.next().unwrap_or("") {
                    "side" => Cell::Side,
                    "occupied" => Cell::Occupied,
                    "angle" => Cell::Angle,
                    "distance" => Cell::Distance,
                    "radial" => Cell::Radial,
                    "radius" => Cell::Radius,
                    "delta" => Cell::Delta,
                    "length" => Cell::Length,
                    "name" => Cell::Name,
                    "description" => Cell::Description,
                    _ => return Err(bad()),
                };
                Message::Traverse(T::Edit(k, c, it.next().unwrap_or("").to_string()))
            }
            "side" => {
                let (k, name) = value.split_once(':').ok_or_else(bad)?;
                Message::Traverse(T::SetSide(row(k)?, Side::from_name(name).ok_or_else(bad)?))
            }
            "row" => {
                let (k, a) = value.split_once(':').ok_or_else(bad)?;
                let a = match a {
                    "insert_before" => RowAction::InsertBefore,
                    "insert_after" => RowAction::InsertAfter,
                    "delete" => RowAction::Delete,
                    "move_up" => RowAction::MoveUp,
                    "move_down" => RowAction::MoveDown,
                    "renumber" => RowAction::Renumber,
                    "copy" => RowAction::Copy,
                    "copy_selected" => RowAction::CopySelected,
                    _ => return Err(bad()),
                };
                Message::Traverse(T::Row(row(k)?, a))
            }
            "draw" => Message::Traverse(T::Draw(match value {
                "both" => DrawMode::PointsAndLines,
                "points" => DrawMode::Points,
                "lines" => DrawMode::Lines,
                _ => return Err(bad()),
            })),
            "zoom" => Message::Traverse(T::Zoom(match value {
                "extents" => ZoomMode::Extents,
                "row" => ZoomMode::CurrentRow,
                "none" => ZoomMode::None,
                _ => return Err(bad()),
            })),
            "arcs" => Message::Traverse(T::Arcs(on(value))),
            "unsaved" => Message::TraverseUnsaved(match value {
                "save" => U::Save,
                "discard" => U::Discard,
                "cancel" => U::Cancel,
                _ => return Err(bad()),
            }),
            "set" => {
                let (f, v) = value.split_once(':').ok_or_else(bad)?;
                let v = on(v);
                Message::TraverseSettings(match f {
                    "auto_scale" => SM::AutoScale(v),
                    "decimal_dms" => SM::Format(if v { AngleFormat::DecimalDms } else { AngleFormat::Decimal }),
                    "overwrite" => SM::Overwrite(v),
                    "erase_new" => SM::EraseOnNew(v),
                    "erase_open" => SM::EraseOnOpen(v),
                    "erase_load" => SM::EraseOnLoad(v),
                    "erase_close" => SM::EraseOnClose(v),
                    _ => return Err(bad()),
                })
            }
            "settings_ok" => Message::TraverseSettings(SM::Ok),
            "settings_cancel" => self.to_open_tool(crate::app::ModalKind::TraverseSettings, Message::CloseModal),
            _ => return Err(bad()),
        })
    }

    /// Traverse Adjustment, one "key=value" per call: "source=<file>",
    /// "start=|end=|closure=<point>" (typed and left),
    /// "pick=start|end|closure", "observed=|closure_direction=<bearing
    /// or degrees>" (typed and left), "pick_direction=observed|closure",
    /// "angular=on|off",
    /// "apply=Compass|Transit|Crandall|Grant Line", "row=<n>",
    /// "report=<file>" (current method) or "report_all=<file>",
    /// "apply_path=<file>" (Apply Adjustment), "settings", "done";
    /// COGO Adjustment Settings: "include=<0-3>:on|off",
    /// "default=<0-3>", "color=<0-3>:<r>,<g>,<b>",
    /// "angular_color=<r>,<g>,<b>", "curves=chord|pi",
    /// "settings_ok", "settings_apply", "settings_cancel".
    fn ui_traverse_adjust(&mut self, req: &Value) -> Result<Message, Value> {
        use crate::modules::civil::traverse::{CurveMode, Method};
        use crate::ui::window::traverse_adjust::{AdjustMsg as A, AdjustSettingsMsg as S, PointField as F};
        let spec = string(req, "value")?;
        let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
        let bad = || failure("invalid_value", spec);
        let rgb = |v: &str| -> Result<[u8; 3], _> {
            let p: Vec<u8> = v.split(',').filter_map(|c| c.trim().parse().ok()).collect();
            (p.len() == 3).then(|| [p[0], p[1], p[2]]).ok_or_else(bad)
        };
        let field = |v: &str| match v {
            "start" => Ok(F::Start),
            "end" => Ok(F::End),
            "closure" => Ok(F::Closure),
            _ => Err(bad()),
        };
        Ok(if key.starts_with("settings") || matches!(key, "include" | "default" | "color" | "angular_color" | "curves" | "extend_tangents") {
            if key == "settings" {
                Message::TraverseAdjust(A::Settings)
            } else if key == "settings_cancel" {
                self.to_open_tool(crate::app::ModalKind::TraverseAdjustSettings, Message::CloseModal)
            } else {
                Message::TraverseAdjustSettings(match key {
                    "include" => {
                        let (k, v) = value.split_once(':').ok_or_else(bad)?;
                        S::Include(k.parse().ok().filter(|k: &usize| *k < 4).ok_or_else(bad)?, v == "on")
                    }
                    "default" => S::Default(value.parse().ok().filter(|k: &usize| *k < 4).ok_or_else(bad)?),
                    "color" => {
                        let (k, v) = value.split_once(':').ok_or_else(bad)?;
                        S::Color(k.parse().ok().filter(|k: &usize| *k < 4).ok_or_else(bad)?, rgb(v)?)
                    }
                    "angular_color" => S::AngularColor(rgb(value)?),
                    "curves" => S::Curves(if value == "pi" { CurveMode::AtPi } else { CurveMode::AcrossChord }),
                    "extend_tangents" => S::ExtendTangents(value == "on"),
                    "settings_ok" => S::Ok,
                    "settings_apply" => S::Apply,
                    _ => return Err(bad()),
                })
            }
        } else {
            match key {
                "source" => Message::TraverseAdjust(A::SourcePath(value.into())),
                "start" | "end" | "closure" => {
                    let f = field(key)?;
                    let set = match f {
                        F::Start => A::Start(value.to_string()),
                        F::End => A::End(value.to_string()),
                        F::Closure => A::Closure(value.to_string()),
                    };
                    let _ = self.on_traverse_adjust(set);
                    Message::TraverseAdjust(A::Commit(f))
                }
                "pick" => Message::TraverseAdjust(A::Pick(field(value)?)),
                "observed" | "closure_direction" => {
                    let set = if key == "observed" { A::Observed(value.to_string()) } else { A::ClosureDirection(value.to_string()) };
                    let _ = self.on_traverse_adjust(set);
                    Message::TraverseAdjust(A::CommitDirections)
                }
                "pick_direction" => Message::TraverseAdjust(A::PickDirection(value == "observed")),
                "angular" => Message::TraverseAdjust(A::Angular(value == "on")),
                "apply" => Message::TraverseAdjust(A::Apply(Method::ALL.into_iter().find(|m| m.name().eq_ignore_ascii_case(value)).ok_or_else(bad)?)),
                "row" => Message::TraverseAdjust(A::SelectRow(value.parse().map_err(|_| bad())?)),
                "report" => Message::TraverseAdjust(A::ReportPath(value.into(), false)),
                "report_all" => Message::TraverseAdjust(A::ReportPath(value.into(), true)),
                "apply_path" => Message::TraverseAdjust(A::ApplyPath(value.into())),
                "done" => Message::TraverseAdjust(A::Done),
                _ => return Err(bad()),
            }
        })
    }

    /// The Create Points pallet: "expand=<n>" folds command group n
    /// open or shut, "groups" drops the point group list down or
    /// closes it, "close_groups" closes it, "select=<name>" picks a
    /// group, "properties" opens the picked group's Point Group
    /// Properties, "settings" opens Point Creation Settings, "float"
    /// floats the docked
    /// pallet and "dock=left|right" docks it again.
    fn ui_points_pallet(&mut self, req: &Value) -> Result<Message, Value> {
        use crate::ui::dock::{DockMsg, PanelId};
        use crate::ui::points_menu::PointsMenuMsg as P;
        let spec = string(req, "value")?;
        let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
        let bad = || failure("invalid_value", spec);
        Ok(match key {
            "expand" => Message::PointsMenu(P::Expand(value.parse().map_err(|_| bad())?)),
            "groups" => Message::PointsMenu(P::ToggleGroups),
            "close_groups" => Message::PointsMenu(P::CloseGroups),
            "select" => Message::PointsMenu(P::SelectGroup(value.to_string())),
            "properties" => Message::PointsMenu(P::GroupProperties),
            "settings" => Message::PointsMenu(P::Settings),
            "float" => Message::Dock(DockMsg::FloatOut(PanelId::CreatePoints)),
            "dock" => Message::Dock(DockMsg::DockTo(
                PanelId::CreatePoints,
                match value {
                    "left" => crate::app::config::DockSide::Left,
                    "right" => crate::app::config::DockSide::Right,
                    _ => return Err(bad()),
                },
            )),
            _ => return Err(bad()),
        })
    }

    /// Point Creation Settings, one "key=value" per call: "open",
    /// "fold=<group 0-4>", "layer=<name>" (empty = the current
    /// layer), "<field>=<option label>" for local_coordinates,
    /// grid_coordinates, geographic_coordinates, prompt_elevations,
    /// prompt_names, prompt_descriptions, match_parameters,
    /// disable_keys, echo_coordinates, use_sequential,
    /// supplied_numbers, force_names, existing_numbers,
    /// existing_names, assign_numbers; "<field>=<text>" for
    /// default_elevation, default_description,
    /// point_group_name_template, point_name_template,
    /// next_point_number, point_number_offset, start_point_number;
    /// "ok", "cancel".
    fn ui_points_settings(&mut self, req: &Value) -> Result<Message, Value> {
        use crate::ui::window::point_settings::{Choice, Entry, PointSettingsMsg as S};
        let spec = string(req, "value")?;
        let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
        let bad = || failure("invalid_value", spec);
        Ok(if key == "open" {
            Message::PointsMenu(crate::ui::points_menu::PointsMenuMsg::Settings)
        } else {
            if self.active_modal != Some(crate::app::ModalKind::PointSettings) && !self.focus_dialog(crate::app::ModalKind::PointSettings) {
                return Err(failure("not_open", "Point Creation Settings"));
            }
            match key {
                "cancel" => Message::CloseModal,
                "ok" => Message::PointSettings(S::Ok),
                "fold" => Message::PointSettings(S::Fold(value.parse::<usize>().ok().filter(|g| *g < 5).ok_or_else(bad)?)),
                "layer" => Message::PointSettings(S::Layer(value.to_string())),
                _ => {
                    if let Some(c) = Choice::ALL.into_iter().find(|c| c.key() == key && *c != Choice::Layer) {
                        Message::PointSettings(S::Pick(c, value.to_string()))
                    } else if let Some(e) = Entry::ALL.into_iter().find(|e| e.key() == key) {
                        Message::PointSettings(S::Text(e, value.to_string()))
                    } else {
                        return Err(bad());
                    }
                }
            }
        })
    }

    /// The windows of the Create Points tools, one "key=value" per
    /// call. Point Group Properties: "tab=<information|point_groups|
    /// raw_desc_matching|include|exclude|query_builder|overrides|
    /// point_list|summary>", "name=", "description=", "point_style=",
    /// "label_style=", "locked=0|1", "raw_code=<k>:0|1" (Raw Desc
    /// Matching code k), "group=<k>:0|1", "include=<k>:<text>" /
    /// "exclude=<k>:<text>" (rule k on with the text; k 0 numbers,
    /// 1 elevations, 2 names, 3 raw, 4 full descriptions),
    /// "include_off=<k>", "exclude_off=<k>", "include_all=0|1",
    /// "pick=include|exclude", "case=0|1", "modify=0|1",
    /// "insert_row", "delete_row", "select_row=<k>",
    /// "row=<k>:<set operator>:<0-3 open>:<property 0-4>:<operator>:
    /// <value>:<0-3 close>", "reset", "override=<k>:0|1",
    /// "override_text=<k>:<text>", "list_filter=<text>",
    /// "list_sort=<column title>", "list_switch=grid|full|name|raw|styles|
    /// columns", "list_pick=<number>", "list_show[=<number>]",
    /// "apply", "ok", "cancel".
    /// Create COGO Points (corridor): "range=entire|user",
    /// "baseline=<name>", "start=", "end=", "group_name=",
    /// "code=<k>:0|1", "pick_baseline", "pick_station=start|end",
    /// "drag=start|end:<0..1 along the range bar>",
    /// "ok". Create Blocks from COGO Points:
    /// "spatial=none|display|window", "pick_window", "group=<k>:0|1",
    /// "pick_groups", "picker=<k>:0|1", "picker_move=top|up|down|
    /// bottom", "picker_apply", "picker_ok", "picker_cancel",
    /// "existing=<block>", "new=<name>", "layer=<name>", "ok". The
    /// duplicate block question: "skip", "overwrite", "cancel".
    /// Duplicate Point Number: "resolution=<label>", "offset=",
    /// "sequence=", "apply_all=0|1", "ok", "cancel".
    fn ui_points_tool_dialog(&mut self, req: &Value) -> Result<Message, Value> {
        let spec = string(req, "value")?;
        let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
        let bad = || failure("invalid_value", spec);
        Ok(if self.active_modal == Some(crate::app::ModalKind::PointGroup) || self.focus_dialog(crate::app::ModalKind::PointGroup) {
            use crate::modules::civil::point_group_query::{Attr, Joint, Op};
            use crate::ui::window::point_group::{PgTab, PointGroupMsg as G};
            let pair = || value.split_once(':').and_then(|(k, v)| Some((k.parse::<usize>().ok()?, v.to_string())));
            let on = |v: &str| v == "1" || v == "on";
            if key == "cancel" {
                Message::CloseModal
            } else {
            Message::PointGroup(match key {
                "tab" => G::Tab(PgTab::of(value).ok_or_else(bad)?),
                "name" => G::Name(value.into()),
                "description" => G::Description(value.into()),
                "point_style" => G::PointStyle(value.into()),
                "label_style" => G::LabelStyle(value.into()),
                "locked" => G::Locked(on(value)),
                "raw_code" => pair().map(|(k, v)| G::RawCode(k, on(&v))).ok_or_else(bad)?,
                "group" => pair().map(|(k, v)| G::Group(k, on(&v))).ok_or_else(bad)?,
                "include" | "exclude" => pair().map(|(k, v)| G::SetRule(key == "exclude", k, v)).ok_or_else(bad)?,
                "include_off" | "exclude_off" => G::Rule(key == "exclude_off", value.parse().map_err(|_| bad())?, false),
                "include_all" => G::IncludeAll(on(value)),
                "pick" => G::Pick(value == "exclude"),
                "case" => G::CaseSensitive(on(value)),
                "modify" => G::ModifyQuery(on(value)),
                "insert_row" => G::InsertRow,
                "delete_row" => G::DeleteRow,
                "select_row" => G::SelectRow(value.parse().map_err(|_| bad())?),
                "row" => {
                    let p: Vec<&str> = value.splitn(7, ':').collect();
                    if p.len() != 7 {
                        return Err(bad());
                    }
                    let k: usize = p[0].parse().map_err(|_| bad())?;
                    let joint = Joint::ALL.into_iter().find(|j| j.label().eq_ignore_ascii_case(p[1])).ok_or_else(bad)?;
                    let attr = *Attr::ALL.get(p[3].parse::<usize>().map_err(|_| bad())?).ok_or_else(bad)?;
                    let op = Op::ALL.into_iter().find(|o| o.label() == p[4]).ok_or_else(bad)?;
                    let count = |v: &str| v.parse::<u8>().unwrap_or(u8::from(on(v))).min(crate::modules::civil::point_group_query::MAX_PARENS);
                    for m in [G::RowJoint(k, joint), G::RowOpen(k, count(p[2])), G::RowAttr(k, attr), G::RowOp(k, op), G::RowValue(k, p[5].into())] {
                        let _ = self.on_point_group(m);
                    }
                    G::RowClose(k, count(p[6]))
                }
                "reset" => G::Reset,
                "override" => pair().map(|(k, v)| G::Override(k, on(&v))).ok_or_else(bad)?,
                "override_text" => pair().map(|(k, v)| G::OverrideText(k, v)).ok_or_else(bad)?,
                "list_filter" => G::ListFilter(value.into()),
                "list_sort" => G::ListSort(crate::ui::window::point_group::ListCol::of(value).ok_or_else(bad)?),
                "list_switch" => {
                    use crate::ui::window::point_group::ListSwitch as S;
                    G::ListSwitch(match value {
                        "grid" => S::Grid,
                        "full" => S::Full,
                        "name" => S::Name,
                        "raw" => S::Raw,
                        "styles" => S::Styles,
                        "columns" => S::Columns,
                        _ => return Err(bad()),
                    })
                }
                "list_pick" => G::ListPick(value.parse().map_err(|_| bad())?),
                "list_show" => G::ListShow(value.parse().ok()),
                "apply" => G::Apply,
                "ok" => G::Ok,
                _ => return Err(bad()),
            })
            }
        } else if let Some(kind) = [
            crate::app::ModalKind::CorridorPoints,
            crate::app::ModalKind::PointBlocks,
            crate::app::ModalKind::BlockDuplicate,
            crate::app::ModalKind::DuplicatePoint,
        ]
        .into_iter()
        .find(|k| self.active_modal == Some(*k) || self.focus_dialog(*k))
        {
            use crate::app::ModalKind as K;
            use crate::ui::window::point_tools::{PointToolMsg as P, Resolution, Spatial};
            let pair = || value.split_once(':').and_then(|(k, v)| Some((k.parse::<usize>().ok()?, v == "1" || v == "on")));
            if key == "cancel" {
                Message::CloseModal
            } else {
                Message::PointTool(match (kind, key) {
                    (K::CorridorPoints, "range") => P::UserRange(value == "user"),
                    (K::CorridorPoints, "baseline") => P::Baseline(value.into()),
                    (K::CorridorPoints, "start") => P::Start(value.into()),
                    (K::CorridorPoints, "end") => P::End(value.into()),
                    (K::CorridorPoints, "group_name") => P::GroupName(value.into()),
                    (K::CorridorPoints, "code") => pair().map(|(k, v)| P::Code(k, v)).ok_or_else(bad)?,
                    (K::CorridorPoints, "pick_baseline") => P::PickBaseline,
                    (K::CorridorPoints, "pick_station") => P::PickStation(value == "end"),
                    // A range bar handle dragged to a fraction along the bar.
                    (K::CorridorPoints, "drag") => {
                        let (which, t) = value.split_once(':').ok_or_else(bad)?;
                        let t: f64 = t.parse().map_err(|_| bad())?;
                        let end = which == "end";
                        let s = self.point_ui.point_tools.corridor.as_ref().and_then(|w| w.drag_handle(end, t));
                        P::RangeDrag(end, s.ok_or_else(|| failure("disabled", "The range bar has no handles unless the range is specified"))?)
                    }
                    (K::CorridorPoints, "ok") => P::CorridorOk,
                    (K::PointBlocks, "spatial") => P::Spatial(match value {
                        "display" => Spatial::CurrentDisplay,
                        "window" => Spatial::Window,
                        _ => Spatial::None,
                    }),
                    (K::PointBlocks, "pick_window") => P::PickWindow,
                    (K::PointBlocks, "group") => pair().map(|(k, v)| P::BlockGroup(k, v)).ok_or_else(bad)?,
                    (K::PointBlocks, "pick_groups") => P::PickGroups,
                    (K::PointBlocks, "picker") => pair().map(|(k, v)| P::PickerRow(k, v)).ok_or_else(bad)?,
                    (K::PointBlocks, "picker_move") => P::PickerMove(match value {
                        "top" => crate::ui::window::point_tools::Move::Top,
                        "up" => crate::ui::window::point_tools::Move::Up,
                        "down" => crate::ui::window::point_tools::Move::Down,
                        "bottom" => crate::ui::window::point_tools::Move::Bottom,
                        _ => return Err(bad()),
                    }),
                    (K::PointBlocks, "picker_apply") => P::PickerApply,
                    (K::PointBlocks, "picker_ok") => P::PickerOk,
                    (K::PointBlocks, "picker_cancel") => P::PickerCancel,
                    (K::PointBlocks, "existing") => {
                        let _ = self.on_point_tool(P::UseExisting(true));
                        P::Existing(value.into())
                    }
                    (K::PointBlocks, "new") => {
                        let _ = self.on_point_tool(P::UseExisting(false));
                        P::NewName(value.into())
                    }
                    (K::PointBlocks, "layer") => P::Layer(value.into()),
                    (K::PointBlocks, "ok") => P::BlocksOk,
                    (K::BlockDuplicate, "skip") => P::BlockSkip,
                    (K::BlockDuplicate, "overwrite") => P::BlockOverwrite,
                    (K::DuplicatePoint, "resolution") => P::Resolution(
                        Resolution::ALL.into_iter().find(|r| r.label().eq_ignore_ascii_case(value)).map(|r| crate::t!(r.label()).into_owned()).ok_or_else(bad)?,
                    ),
                    (K::DuplicatePoint, "offset") => P::Offset(value.into()),
                    (K::DuplicatePoint, "sequence") => P::Sequence(value.into()),
                    (K::DuplicatePoint, "apply_all") => P::ApplyAll(value == "1" || value == "on"),
                    (K::DuplicatePoint, "ok") => P::DuplicateOk,
                    _ => return Err(bad()),
                })
            }
        } else {
            return Err(failure("no_dialog", "No Create Points tool window is open"));
        })
    }
}

/// The styles of the Parcel menu: the style, label detail and marker windows;
/// `None` for the key of another window.
fn parcel_style_step(
    key: &str,
    value: &str,
    spec: &str,
) -> Result<Option<crate::ui::window::parcel_dialogs::ParcelDialogMsg>, Value> {
    use crate::ui::window::parcel_dialogs::ParcelDialogMsg as D;
    let bad = || failure("invalid_value", spec);
    let on = value != "off";
    let style_list = |l: &str| {
        use crate::ui::window::parcel_dialogs::StyleList as L;
        match l {
            "parcel" => Some(L::Parcel),
            "area" => Some(L::Area),
            "line" => Some(L::Line),
            "curve" => Some(L::Curve),
            "marker" => Some(L::Marker),
            _ => None,
        }
    };
    Ok(Some(match key {
        "style_tab" => D::StyleTab(value.parse().map_err(|_| bad())?),
        "style_observe" => D::StyleObserve(value == "on"),
        "style_fill_distance" => D::StyleFillDistance(value.into()),
        "style_template" => D::StyleTemplate(value.into()),
        "style_marker" => D::StyleMarker(value.into()),
        "style_view" => D::StyleView(value.parse().map_err(|_| bad())?),
        "detail_tab" => D::DetailTab(value.parse().map_err(|_| bad())?),
        "marker_page" => D::MarkerPage(marker_edit(value).ok_or_else(bad)?),
        "style_visible" => {
            let (k, b) = value.split_once(':').ok_or_else(bad)?;
            D::StyleVisible(k.parse().map_err(|_| bad())?, b == "on")
        }
        "style_hatch_scale" | "style_hatch_angle" | "style_hatch_pattern" => {
            // "<row>:<value>"
            let (k, v) = value.split_once(':').ok_or_else(bad)?;
            let f = match key {
                "style_hatch_scale" => crate::ui::window::parcel_dialogs::HatchField::Scale,
                "style_hatch_angle" => crate::ui::window::parcel_dialogs::HatchField::Angle,
                _ => crate::ui::window::parcel_dialogs::HatchField::Pattern,
            };
            D::StyleHatch(k.parse().map_err(|_| bad())?, f, v.into())
        }
        "style_row" => {
            // "<row>:<layer|color|linetype|scale|lineweight>:<value>"
            let mut p = value.splitn(3, ':');
            let k = p.next().and_then(|k| k.parse().ok()).ok_or_else(bad)?;
            let f = match p.next() {
                Some("layer") => crate::ui::window::parcel_dialogs::StyleField::Layer,
                Some("color") => crate::ui::window::parcel_dialogs::StyleField::Color,
                Some("linetype") => crate::ui::window::parcel_dialogs::StyleField::Linetype,
                Some("scale") => crate::ui::window::parcel_dialogs::StyleField::Scale,
                Some("lineweight") => crate::ui::window::parcel_dialogs::StyleField::Lineweight,
                _ => return Err(bad()),
            };
            D::StyleRowField(k, f, p.next().unwrap_or("").into())
        }
        "style_menu" => D::StyleMenu(style_list(value).ok_or_else(bad)?),
        "style_action" => {
            use crate::ui::window::parcel_dialogs::StyleAction as A;
            let (l, a) = value.split_once(':').ok_or_else(bad)?;
            let a = match a {
                "new" => A::New,
                "copy" => A::Copy,
                "edit" => A::Edit,
                "pick" => A::Pick,
                _ => return Err(bad()),
            };
            D::StyleAction(style_list(l).ok_or_else(bad)?, a)
        }
        "style_detail" => D::StyleDetail(style_list(value).ok_or_else(bad)?),
        "style_name" => D::StyleEditName(value.into()),
        "style_description" => D::StyleEditDescription(value.into()),
        "style_ok" => D::StyleEditOk,
        "style_apply" => D::StyleEditApply,
        "style_cancel" => D::StyleEditCancel,
        "template_edit" => D::StyleTemplateEdit,
        "template_text" => D::StyleTemplateText(value.into()),
        "template_field" => D::StyleTemplateField(value.parse().map_err(|_| bad())?),
        "template_insert" => D::StyleTemplateInsert,
        "template_add" => D::StyleTemplateAdd(value.parse().map_err(|_| bad())?),
        "summary_group" => {
            // "<group>:on|off" (on opens it)
            let (g, o) = value.split_once(':').ok_or_else(bad)?;
            D::StyleSummaryGroup(g.parse().map_err(|_| bad())?, o == "on")
        }
        "summary_all" => D::StyleSummaryAll(on),
        "summary_row" => D::StyleSummaryRow(value.parse().map_err(|_| bad())?),
        "template_ok" => D::StyleTemplateOk,
        "template_cancel" => D::StyleTemplateCancel,
        "detail_style" => D::DetailStyle(value.into()),
        "detail_close" => D::DetailClose,
        "detail_cancel" => D::DetailCancel,
        _ => return Ok(None),
    }))
}

/// One edit of a label's marker page:
/// `<type|custom|circle|square|block|size_type|size|fixed|rotation|orientation|leader_stops>:<value>`
/// (`fixed:<0-2>:<value>`).
fn marker_edit(value: &str) -> Option<crate::ui::window::parcel_dialogs::MarkerEdit> {
    use crate::ui::window::parcel_dialogs::MarkerEdit as E;
    let (f, v) = value.split_once(':')?;
    let n = |v: &str| v.parse::<u8>().ok();
    Some(match f {
        "type" => E::Type(n(v)?),
        "custom" => E::Custom(n(v)?),
        "circle" => E::Circle(v == "on"),
        "square" => E::Square(v == "on"),
        "block" => E::Block(v.into()),
        "size_type" => E::SizeType(usize::from(n(v)?)),
        "size" => E::Size(v.into()),
        "fixed" => {
            let (k, v) = v.split_once(':')?;
            E::Fixed(usize::from(n(k)?), v.into())
        }
        "rotation" => E::Rotation(v.into()),
        "orientation" => E::Orientation(n(v)?),
        "leader_stops" => E::LeaderStops(v == "on"),
        _ => return None,
    })
}

/// One field or button of a Feature Line menu window.
fn feature_line_step(
    key: &str,
    value: &str,
    spec: &str,
) -> Result<crate::ui::window::feature_line_dialogs::FeatureLineDialogMsg, Value> {
    use crate::ui::window::feature_line_dialogs::{FeatureLineDialogMsg as F, LayerChoice};
    let on = value != "off";
    let at = |v: &str| v.parse::<usize>().map_err(|_| failure("invalid_value", spec));
    let row = |v: &str| {
        let (k, rest) = v.split_once(':').unwrap_or((v, ""));
        at(k).map(|k| (k, rest.to_string()))
    };
    Ok(match key {
        "site" => F::Site(value.into()),
        "new_site" => F::NewSite,
        "name" => F::NameOn(on),
        "style" => F::Style(value.into()),
        "style_on" => F::StyleOn(on),
        "layer" => F::LayerName(value.into()),
        "layer_choice" => F::Layer(match value {
            "current" => LayerChoice::Current,
            "entity" => LayerChoice::Entity,
            _ => LayerChoice::Named,
        }),
        "erase" => F::Erase(on),
        "assign" => F::Assign(on),
        "weed" => F::Weed(on),
        "profile" => F::Profile(value.into()),
        "profile_list" => F::ProfileListOpen,
        "mid_ordinate" => F::MidOrdinate(value.into()),
        "spiral" => F::Spiral(value.into()),
        "dynamic" => F::Dynamic(on),
        "template" => F::TemplateOpen,
        "template_name" => F::TemplateName(value.into()),
        "template_ok" => F::TemplateOk,
        "assign_mode" => F::AssignMode(at(value)?),
        "assign_elevation" => F::AssignElevation(value.into()),
        "assign_surface" => F::AssignSurface(value.into()),
        "assign_ok" => F::AssignOk,
        "weed_angle" => F::WeedAngleValue(value.into()),
        "weed_grade" => F::WeedGradeValue(value.into()),
        "weed_length" => F::WeedLengthValue(value.into()),
        "weed_distance" => F::WeedDistanceValue(value.into()),
        "weed_ok" => F::WeedOk,
        "list_pick" => F::ListPick(at(value)?),
        "list_ok" => F::ListOk,
        "row" => {
            let (k, v) = row(value)?;
            F::RowOn(k, v != "off")
        }
        "row_site" => {
            let (k, v) = row(value)?;
            F::RowSite(k, v)
        }
        "row_style" => {
            let (k, v) = row(value)?;
            F::RowStyle(k, v)
        }
        "all" => F::AllOn(on),
        "join" => F::Join(on),
        "settings" => F::SettingsOpen,
        "settings_ok" => F::SettingsOk,
        "extract" => F::Extract,
        "ok" => F::Ok,
        _ => return Err(failure("invalid_value", spec)),
    })
}
