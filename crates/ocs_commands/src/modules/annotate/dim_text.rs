//! The text and the text angle a dimension command takes while it runs
//! (Mtext, Text, Angle), the same way in every one of them.

use glam::DVec3;

use crate::command::result::HostRequest;
use crate::command::{refuse_value, CmdResult, InputKind};

/// The text options of a running dimension command.
#[derive(Default)]
pub(super) struct DimensionText {
    /// Text that replaces the measured value (None = the measurement).
    pub value: Option<String>,
    /// Explicit text rotation in radians (None = follow the UCS/style).
    pub angle: Option<f64>,
    /// The next typed line is the text.
    pub awaiting_text: bool,
    /// The next typed value is the text angle.
    pub awaiting_angle: bool,
}

impl DimensionText {
    /// Whether the next typed input is the text or its angle, not an option
    /// or a point.
    pub fn awaiting(&self) -> bool {
        self.awaiting_text || self.awaiting_angle
    }

    /// A blank value or the `<>` placeholder keeps the measurement.
    pub fn set_override(&mut self, value: &str) {
        let value = value.trim();
        self.value = (!value.is_empty() && value != "<>").then(|| value.to_string());
    }

    /// Take a typed line when the text or its angle is awaited; `None` when
    /// neither is. A blank angle follows the UCS/style again, and one that
    /// cannot be read is refused.
    pub fn take_typed(&mut self, text: &str) -> Option<CmdResult> {
        if self.awaiting_text {
            self.set_override(text);
            self.awaiting_text = false;
            return Some(CmdResult::NeedPoint);
        }
        if self.awaiting_angle {
            let value = text.trim();
            self.angle = if value.is_empty() {
                None
            } else if let Some(angle) = crate::entities::common::parse_typed_angle(value) {
                Some(angle)
            } else {
                return refuse_value("Not a numeric value");
            };
            self.awaiting_angle = false;
            return Some(CmdResult::NeedPoint);
        }
        None
    }

    /// A bare Enter leaves the text or the angle as it was; false when
    /// neither was awaited.
    pub fn stop_awaiting(&mut self) -> bool {
        let awaiting = self.awaiting();
        self.awaiting_text = false;
        self.awaiting_angle = false;
        awaiting
    }

    pub fn input_kind(&self) -> InputKind {
        if self.awaiting_text {
            InputKind::FreeText
        } else if self.awaiting_angle {
            InputKind::SingleToken
        } else {
            InputKind::Point
        }
    }

    /// Open the MTEXT editor on the text at `pos`.
    pub fn edit(&self, pos: DVec3) -> CmdResult {
        CmdResult::Request(HostRequest::SuspendForDimensionText {
            pos,
            initial: self.value.clone().unwrap_or_default(),
        })
    }
}
