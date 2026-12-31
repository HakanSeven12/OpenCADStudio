//! The pointer, layers, grips, and the panels of what is being drawn.

use super::*;
use crate::ui::messages::GripMsg;
use crate::ui::window::layers::LayerMsg;

impl OpenCADStudio {
    /// The step of the action `name`, or `None` when it is not one of these.
    pub(super) fn ui_drawing_action(&mut self, name: &str, req: &Value) -> Result<Option<UiStep>, Value> {
        let msg = match name {
            "view_background" => self.ui_view_background(req)?,
            "hatch_panel" => self.ui_hatch_panel(req)?,
            "hatch_boundary_warning" => self.ui_hatch_boundary_warning(req)?,
            "image_adjust" => self.ui_image_adjust(req)?,
            "matchprop_settings" => self.ui_matchprop_settings(req)?,
            "grip_menu_pick" => self.ui_grip_menu_pick(req)?,
            "pointer_move"
            | "pointer_press"
            | "pointer_release"
            | "pointer_right_press"
            | "pointer_right_release" => return self.ui_pointer(name, req).map(Some),
            "layer_visible" | "layer_locked" | "layer_frozen" | "layer_current" => return self.ui_layer(name, req).map(Some),
            _ => return Ok(None),
        };
        Ok(Some(UiStep::Send(Box::new(msg))))
    }

    /// The -VIEW Background dialog, one field per call: "type=gradient",
    /// "color|top|middle|bottom=r,g,b", "three=1", "rotation=30",
    /// "image=<path>", "position=center|stretch|tile", "aspect=1", "offset=x,y" (pixels), "scale=x,y",
    /// "step=offset_x|offset_y|scale_x|scale_y,+1|-1", "reset",
    /// "apply" or "cancel".
    fn ui_view_background(&mut self, req: &Value) -> Result<Message, Value> {
        use crate::ui::window::pdf_dialogs::{BgKind, BgPosition, PdfDialogMsg as P};
        if !self.focus_dialog(crate::app::ModalKind::ViewBackground) {
            return Err(failure("no_dialog", "The Background dialog is not open"));
        }
        let spec = string(req, "value")?;
        let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
        let bad = || failure("invalid_value", spec);
        let rgb = || -> Result<[u8; 3], Value> {
            let parts: Vec<u8> = value
                .split(',')
                .map(|part| part.trim().parse::<u8>())
                .collect::<Result<_, _>>()
                .map_err(|_| bad())?;
            <[u8; 3]>::try_from(parts).map_err(|_| bad())
        };
        Ok(match key {
            "cancel" => Message::CloseModal,
            "apply" => Message::PdfDialog(P::BgApply),
            "type" => Message::PdfDialog(P::BgKind(match value {
                "none" => BgKind::None,
                "solid" => BgKind::Solid,
                "gradient" => BgKind::Gradient,
                "image" => BgKind::Image,
                _ => return Err(bad()),
            })),
            "color" => Message::PdfDialog(P::BgColor(0, rgb()?)),
            "top" => Message::PdfDialog(P::BgColor(1, rgb()?)),
            "middle" => Message::PdfDialog(P::BgColor(2, rgb()?)),
            "bottom" => Message::PdfDialog(P::BgColor(3, rgb()?)),
            "three" => Message::PdfDialog(P::BgThree(value == "1")),
            "rotation" => Message::PdfDialog(P::BgRotation(value.to_string())),
            "image" => Message::PdfDialog(P::BgImage(value.to_string())),
            "position" => Message::PdfDialog(P::BgPosition(match value {
                "center" => BgPosition::Center,
                "stretch" => BgPosition::Stretch,
                "tile" => BgPosition::Tile,
                _ => return Err(bad()),
            })),
            "aspect" => Message::PdfDialog(P::BgAspect(value == "1")),
            "offset" | "scale" => {
                let pair: Vec<String> = value
                    .split(',')
                    .map(|part| part.trim().to_string())
                    .collect();
                let pair = <[String; 2]>::try_from(pair).map_err(|_| bad())?;
                if pair
                    .iter()
                    .any(|v| v.parse::<f64>().map_or(true, |v| !v.is_finite()))
                {
                    return Err(bad());
                }
                if key == "offset" {
                    Message::PdfDialog(P::BgOffset(pair))
                } else {
                    Message::PdfDialog(P::BgScale(pair))
                }
            }
            "step" => {
                // step=offset_x|offset_y|scale_x|scale_y,+1|-1
                let (field, dir) = value.split_once(',').ok_or_else(bad)?;
                let field = match field {
                    "offset_x" => 0,
                    "offset_y" => 1,
                    "scale_x" => 2,
                    "scale_y" => 3,
                    _ => return Err(bad()),
                };
                let dir: i8 = dir.trim().parse().map_err(|_| bad())?;
                Message::PdfDialog(P::BgStep(field, dir))
            }
            "reset" => Message::PdfDialog(P::BgReset),
            _ => return Err(bad()),
        })
    }

    /// The Hatch panel of a running HATCH / GRADIENT, one edit per
    /// call: "kind=solid|gradient|pattern|user", "pattern=<name>",
    /// "gradient=<label>", "color=<label>", "background=<label>",
    /// "angle=<deg>", "scale=<n>", "spacing=<n>", "double=on|off",
    /// "origin_x=<n>", "origin_y=<n>", "method=pick|select|draw",
    /// "associative=on|off", "separate=on|off", "keep=on|off",
    /// "island=normal|outer|ignore", "gap=<n>", "layer=<name>",
    /// "transparency=<0-90 or empty>", "color1=<label>",
    /// "color2=<label>", "draw_order=<0-4>", "annotative=on|off",
    /// "ok" or "cancel".
    fn ui_hatch_panel(&mut self, req: &Value) -> Result<Message, Value> {
        use crate::ui::window::hatch_panel::HatchPanelMsg as H;
        let i = self.active_tab;
        if self.tabs[i]
            .active_cmd
            .as_ref()
            .and_then(|command| command.hatch_panel().and_then(|c| c.hatch_settings()))
            .is_none()
        {
            return Err(failure("no_dialog", "No HATCH or GRADIENT is running"));
        }
        let spec = string(req, "value")?;
        let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
        let on = matches!(value, "on" | "1" | "true");
        let text = value.to_string();
        let code = |names: &[&str]| {
            names
                .iter()
                .position(|name| *name == value)
                .map(|code| code as u8)
                .ok_or_else(|| failure("invalid_value", spec))
        };
        let message = match key {
            "kind" => H::Kind(code(&["solid", "gradient", "pattern", "user"])?),
            "pattern" => H::Pattern(text),
            "gradient" => H::Gradient(text),
            "color" => H::Color(text),
            "background" => H::Background(text),
            "angle" => H::Angle(text),
            "scale" => H::Scale(text),
            "spacing" => H::Spacing(text),
            "double" => H::Double(on),
            "origin_x" => H::OriginX(text),
            "origin_y" => H::OriginY(text),
            "method" => H::Method(code(&["pick", "select", "draw"])?),
            "associative" => H::Associative(on),
            "separate" => H::Separate(on),
            "keep" => H::KeepBoundaries(on),
            "island" => H::Islands(code(&["normal", "outer", "ignore"])?),
            "gap" => H::Gap(text),
            "layer" => H::Layer(text),
            "transparency" => H::Transparency(text),
            "color1" => H::GradientColor1(text),
            "color2" => H::GradientColor2(text),
            "draw_order" => H::DrawOrder(code(&["0", "1", "2", "3", "4"])?),
            "annotative" => H::Annotative(on),
            "ok" => H::Accept,
            "cancel" => H::Cancel,
            _ => return Err(failure("invalid_value", spec)),
        };
        Ok(Message::HatchPanel(message))
    }

    /// The boundary warning of an empty-area HATCH pick: "details",
    /// "dont_show" (ticks "Do not show this message again"), "zoom" (Zoom
    /// to gap), "close".
    fn ui_hatch_boundary_warning(&mut self, req: &Value) -> Result<Message, Value> {
        use crate::ui::window::hatch_dialogs::HatchDialogMsg as H;
        if !self.focus_dialog(crate::app::ModalKind::HatchBoundaryWarning) {
            return Err(failure(
                "no_dialog",
                "The hatch boundary warning is not open",
            ));
        }
        let state = self.hatch_ui.hatch_boundary_warning.clone().unwrap_or_default();
        Ok(match string(req, "value")? {
            "details" => Message::HatchDialog(H::WarningDetails(!state.details)),
            "dont_show" => Message::HatchDialog(H::WarningDontShow(true)),
            "zoom" if state.gaps_marked.is_some() => Message::HatchDialog(H::WarningZoom),
            "close" => Message::HatchDialog(H::WarningClose),
            other => return Err(failure("invalid_value", other)),
        })
    }

    /// The Image Adjust dialog, one field per call: "brightness=70",
    /// "contrast=40", "fade=20" (the bar), "type=fade,abc" (typed into
    /// the box), "step=brightness,+1|-1", "reset", "apply" or "cancel".
    fn ui_image_adjust(&mut self, req: &Value) -> Result<Message, Value> {
        use crate::ui::window::pdf_dialogs::PdfDialogMsg as P;
        if !self.focus_dialog(crate::app::ModalKind::ImageAdjust) {
            return Err(failure("no_dialog", "The Image Adjust dialog is not open"));
        }
        let spec = string(req, "value")?;
        let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
        let bad = || failure("invalid_value", spec);
        let row = |name: &str| match name.trim() {
            "brightness" => Ok(0u8),
            "contrast" => Ok(1),
            "fade" => Ok(2),
            _ => Err(bad()),
        };
        Ok(match key {
            "cancel" => Message::CloseModal,
            "apply" => Message::PdfDialog(P::IaApply),
            "reset" => Message::PdfDialog(P::IaReset),
            "brightness" | "contrast" | "fade" => {
                let v: u8 = value
                    .trim()
                    .parse()
                    .ok()
                    .filter(|v| *v <= 100)
                    .ok_or_else(bad)?;
                Message::PdfDialog(P::IaValue(row(key)?, v))
            }
            "type" => {
                let (name, typed) = value.split_once(',').ok_or_else(bad)?;
                Message::PdfDialog(P::IaText(row(name)?, typed.to_string()))
            }
            "step" => {
                let (name, dir) = value.split_once(',').ok_or_else(bad)?;
                let dir: i8 = dir.trim().parse().map_err(|_| bad())?;
                Message::PdfDialog(P::IaStep(row(name)?, dir))
            }
            _ => return Err(bad()),
        })
    }

    /// MATCHPROP's Property Settings: "toggle=<MATCHMODE bit>",
    /// "all", "none", "ok", "cancel".
    fn ui_matchprop_settings(&mut self, req: &Value) -> Result<Message, Value> {
        use crate::ui::window::pdf_dialogs::PdfDialogMsg as M;
        if !self.focus_dialog(crate::app::ModalKind::MatchPropSettings) {
            return Err(failure("no_dialog", "Property Settings is not open"));
        }
        let value = string(req, "value")?;
        let (key, arg) = value.split_once('=').unwrap_or((value, ""));
        Ok(match key {
            "toggle" => match arg.trim().parse::<u32>() {
                Ok(bit) if bit.is_power_of_two() => Message::PdfDialog(M::MpToggle(bit)),
                _ => return Err(failure("invalid_value", value)),
            },
            "all" => Message::PdfDialog(M::MpAll),
            "none" => Message::PdfDialog(M::MpNone),
            "ok" => Message::PdfDialog(M::MpOk),
            "cancel" => Message::CloseModal,
            _ => return Err(failure("invalid_value", "Unknown setting")),
        })
    }

    /// Choose an entry of the open multi-functional grip menu by its
    /// position (0 = first), as a click on it does.
    fn ui_grip_menu_pick(&mut self, req: &Value) -> Result<Message, Value> {
        let entries = self
            .grip_edit.grip_popup
            .as_ref()
            .map_or(0, |popup| popup.items.len());
        if entries == 0 {
            return Err(failure("menu_closed", "No grip menu is open"));
        }
        let index = string(req, "value")?
            .parse::<usize>()
            .ok()
            .filter(|index| *index < entries)
            .ok_or_else(|| failure("invalid_value", "value is a menu entry index"))?;
        Ok(Message::Grip(GripMsg::MenuPick(index)))
    }

    fn ui_pointer(&mut self, name: &str, req: &Value) -> Result<UiStep, Value> {
        let x = req["x"]
            .as_f64()
            .filter(|v| v.is_finite())
            .ok_or_else(|| failure("invalid_point", "Missing finite x"))?
            as f32;
        let y = req["y"]
            .as_f64()
            .filter(|v| v.is_finite())
            .ok_or_else(|| failure("invalid_point", "Missing finite y"))?
            as f32;
        let size = self.tabs[self.active_tab]
            .scene
            .selection
            .borrow()
            .view
            .vp_size;
        if x < 0. || y < 0. || x > size.0 || y > size.1 {
            return Err(failure(
                "outside_viewport",
                "Pointer coordinates are outside viewport_size",
            ));
        }
        let move_task = self.update(Message::Viewport(ViewportMsg::Move(iced::Point::new(x, y))));
        let event = match name {
            "pointer_press" => self.update(Message::Viewport(ViewportMsg::LeftPress)),
            "pointer_release" => self.update(Message::Viewport(ViewportMsg::LeftRelease)),
            // Right button: the context menu / Enter behaviour chosen in
            // Options (see `Message::Viewport(ViewportMsg::RightRelease)`).
            "pointer_right_press" => self.update(Message::Viewport(ViewportMsg::RightPress)),
            "pointer_right_release" => self.update(Message::Viewport(ViewportMsg::RightRelease)),
            _ => Task::none(),
        };
        Ok(UiStep::Done(Task::batch([move_task, event])))
    }

    fn ui_layer(&mut self, name: &str, req: &Value) -> Result<UiStep, Value> {
        let layer = string(req, "layer")?.to_string();
        // The Layer* messages carry the layer name and resolve it to
        // the current panel row at dispatch time (#22) — no index
        // lookup here, so panel sort order cannot mistarget the CLI.
        if !self.tabs[self.active_tab]
            .scene
            .session.document
            .layers
            .contains(&layer)
        {
            return Err(failure("unknown_layer", "Layer does not exist"));
        }
        Ok(UiStep::Send(Box::new(match name {
            "layer_visible" => Message::Layer(LayerMsg::ToggleVisible(layer)),
            "layer_locked" => Message::Layer(LayerMsg::ToggleLock(layer)),
            "layer_frozen" => Message::Layer(LayerMsg::ToggleFreeze(layer)),
            _ => {
                let select = self.update(Message::Layer(LayerMsg::Select(layer)));
                let current = self.update(Message::Layer(LayerMsg::SetCurrent));
                return Ok(UiStep::Done(Task::batch([select, current])));
            }
        })))
    }
}
