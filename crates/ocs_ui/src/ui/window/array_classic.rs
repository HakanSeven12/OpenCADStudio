//! The ARRAYCLASSIC dialog (#4937): a rectangular or polar array set up in
//! one window. Preview makes the copies while the window stays open, so the
//! values can be changed and previewed again before OK keeps them.

use crate::t;
use crate::ui::message::Message;
use crate::ui::style::form::{dialog_button, dialog_button_styled_opt, form_radio, labeled_field};
use iced::widget::{Space, button, checkbox, column, row, text};
use iced::{Element, Fill};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Kind {
    #[default]
    Rectangular,
    Polar,
}

/// The values the copies are made from, in drawing units and degrees.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Params {
    Rectangular {
        rows: u32,
        columns: u32,
        row_offset: f64,
        column_offset: f64,
        angle_deg: f64,
    },
    Polar {
        center: [f64; 2],
        items: u32,
        fill_deg: f64,
        rotate: bool,
    },
}

#[derive(Clone, Copy, Debug)]
pub enum Field {
    Rows,
    Columns,
    RowOffset,
    ColumnOffset,
    Angle,
    CenterX,
    CenterY,
    Items,
    Fill,
}

#[derive(Debug, Clone)]
pub enum ArrayClassicMsg {
    Kind(Kind),
    Field(Field, String),
    Rotate(bool),
    Preview,
    Ok,
    Cancel,
}

#[derive(Clone, Debug)]
pub struct State {
    pub kind: Kind,
    pub rows: String,
    pub columns: String,
    pub row_offset: String,
    pub column_offset: String,
    pub angle: String,
    pub center_x: String,
    pub center_y: String,
    pub items: String,
    pub fill: String,
    pub rotate: bool,
    /// The objects the array copies.
    pub handles: Vec<document::Handle>,
    /// The middle of the objects: where a polar copy that is not rotated
    /// is moved round the center from.
    pub base: [f64; 2],
    /// The values the copies on the drawing were previewed with; they are
    /// taken back before another preview, on Cancel and when OK asks for
    /// other values.
    pub previewed: Option<Params>,
}

impl State {
    /// A 3 x 4 rectangular array spaced `row_offset` x `column_offset`, or
    /// six items over a full turn round a center one column offset left of
    /// the objects' middle `base`.
    pub fn new(handles: Vec<document::Handle>, base: [f64; 2], row_offset: f64, column_offset: f64) -> Self {
        let center = [base[0] - column_offset, base[1]];
        Self {
            kind: Kind::Rectangular,
            rows: "3".into(),
            columns: "4".into(),
            row_offset: trim(row_offset),
            column_offset: trim(column_offset),
            angle: "0".into(),
            center_x: trim(center[0]),
            center_y: trim(center[1]),
            items: "6".into(),
            fill: "360".into(),
            rotate: true,
            handles,
            base,
            previewed: None,
        }
    }

    pub fn update(&mut self, msg: &ArrayClassicMsg) {
        match msg {
            ArrayClassicMsg::Kind(kind) => self.kind = *kind,
            ArrayClassicMsg::Rotate(on) => self.rotate = *on,
            ArrayClassicMsg::Field(field, value) => {
                let slot = match field {
                    Field::Rows => &mut self.rows,
                    Field::Columns => &mut self.columns,
                    Field::RowOffset => &mut self.row_offset,
                    Field::ColumnOffset => &mut self.column_offset,
                    Field::Angle => &mut self.angle,
                    Field::CenterX => &mut self.center_x,
                    Field::CenterY => &mut self.center_y,
                    Field::Items => &mut self.items,
                    Field::Fill => &mut self.fill,
                };
                *slot = value.clone();
            }
            ArrayClassicMsg::Preview | ArrayClassicMsg::Ok | ArrayClassicMsg::Cancel => {}
        }
    }

    /// The values to array with; `None` while a field is not valid or the
    /// array would hold more than `limit` items.
    pub fn params(&self, limit: u64) -> Option<Params> {
        let count = |s: &str| crate::entities::common::parse_typed_count(s).and_then(|n| u32::try_from(n).ok()).filter(|n| *n >= 1);
        let length = |s: &str| crate::entities::common::parse_typed_length(s).filter(|v| v.is_finite());
        let angle = |s: &str| crate::entities::common::parse_typed_angle(s).map(f64::to_degrees).filter(|v| v.is_finite());
        let params = match self.kind {
            Kind::Rectangular => Params::Rectangular {
                rows: count(&self.rows)?,
                columns: count(&self.columns)?,
                row_offset: length(&self.row_offset)?,
                column_offset: length(&self.column_offset)?,
                angle_deg: angle(&self.angle)?,
            },
            Kind::Polar => Params::Polar {
                center: [length(&self.center_x)?, length(&self.center_y)?],
                items: count(&self.items).filter(|n| *n >= 2)?,
                fill_deg: angle(&self.fill).filter(|v| v.abs() > 1e-9)?,
                rotate: self.rotate,
            },
        };
        let total = match params {
            Params::Rectangular { rows, columns, .. } => u64::from(rows) * u64::from(columns),
            Params::Polar { items, .. } => u64::from(items),
        };
        (total <= limit).then_some(params)
    }
}

fn trim(v: f64) -> String {
    let s = format!("{v:.4}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn msg(m: ArrayClassicMsg) -> Message {
    Message::ArrayClassic(m)
}

fn field<'a>(label: &'static str, value: &'a str, field: Field) -> Element<'a, Message> {
    labeled_field(t!(label), value, move |v| msg(ArrayClassicMsg::Field(field, v)), Fill)
}

pub fn view_window(state: &State, limit: u64, sizing: crate::ui::modal::ModalSizing) -> Element<'_, Message> {
    let kinds = row![
        form_radio(t!("Rectangular array"), Kind::Rectangular, Some(state.kind), |k| msg(ArrayClassicMsg::Kind(k))),
        form_radio(t!("Polar array"), Kind::Polar, Some(state.kind), |k| msg(ArrayClassicMsg::Kind(k))),
    ]
    .spacing(16);
    let fields = match state.kind {
        Kind::Rectangular => column![
            field("Rows", &state.rows, Field::Rows),
            field("Columns", &state.columns, Field::Columns),
            field("Row offset", &state.row_offset, Field::RowOffset),
            field("Column offset", &state.column_offset, Field::ColumnOffset),
            field("Angle of array", &state.angle, Field::Angle),
        ],
        Kind::Polar => column![
            field("Center X", &state.center_x, Field::CenterX),
            field("Center Y", &state.center_y, Field::CenterY),
            field("Total number of items", &state.items, Field::Items),
            field("Angle to fill", &state.fill, Field::Fill),
            checkbox(state.rotate)
                .label(t!("Rotate items as copied"))
                .on_toggle(|on| msg(ArrayClassicMsg::Rotate(on))),
        ],
    }
    .spacing(8);
    let valid = state.params(limit).is_some();
    column![
        kinds,
        fields,
        text(crate::tf!("{} object(s) selected", state.handles.len())).size(12),
        row![
            dialog_button_styled_opt(
                t!("Preview"),
                valid.then_some(msg(ArrayClassicMsg::Preview)),
                button::secondary,
            ),
            Space::new().width(Fill),
            dialog_button(t!("Cancel"), msg(ArrayClassicMsg::Cancel), false),
            dialog_button_styled_opt(
                t!("OK"),
                crate::ui::style::form::on_enter_maybe(valid.then_some(msg(ArrayClassicMsg::Ok))),
                button::primary
            ),
        ]
        .spacing(8)
        .align_y(iced::Center),
    ]
    .spacing(12)
    .padding(12)
    .width(sizing.width)
    .height(sizing.height)
    .into()
}

impl Params {
    /// Where each copy goes: one transform per copy, the original left out.
    /// `base` is the objects' middle (see [`State::base`]).
    pub fn transforms(self, base: [f64; 2]) -> Vec<crate::command::EntityTransform> {
        use crate::command::EntityTransform;
        use glam::DVec3;
        match self {
            Params::Rectangular { rows, columns, row_offset, column_offset, angle_deg } => {
                let (sin, cos) = angle_deg.to_radians().sin_cos();
                (0..rows)
                    .flat_map(|r| (0..columns).map(move |c| (r, c)))
                    .skip(1)
                    .map(|(r, c)| {
                        let (x, y) = (column_offset * f64::from(c), row_offset * f64::from(r));
                        EntityTransform::Translate(DVec3::new(x * cos - y * sin, x * sin + y * cos, 0.0))
                    })
                    .collect()
            }
            Params::Polar { center, items, fill_deg, rotate } => {
                // A full turn shares its last step with the first item.
                let full = (fill_deg.abs() - 360.0).abs() < 1e-9;
                let step = fill_deg.to_radians() / f64::from(if full { items } else { items - 1 });
                let center = DVec3::new(center[0], center[1], 0.0);
                let base = DVec3::new(base[0], base[1], 0.0) - center;
                (1..items)
                    .map(|n| {
                        let angle_rad = step * f64::from(n);
                        if rotate {
                            EntityTransform::Rotate { center, axis: DVec3::Z, angle_rad }
                        } else {
                            let (sin, cos) = angle_rad.sin_cos();
                            let moved = DVec3::new(base.x * cos - base.y * sin, base.x * sin + base.y * cos, 0.0);
                            EntityTransform::Translate(moved - base)
                        }
                    })
                    .collect()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::EntityTransform;

    #[test]
    fn copies_go_where_the_dialog_says() {
        let rect = Params::Rectangular { rows: 2, columns: 3, row_offset: 10.0, column_offset: 5.0, angle_deg: 90.0 };
        let t = rect.transforms([0.0, 0.0]);
        assert_eq!(t.len(), 5);
        // The first column step turns from +X to +Y at 90 degrees.
        assert!(matches!(t[0], EntityTransform::Translate(d) if (d - glam::DVec3::new(0.0, 5.0, 0.0)).length() < 1e-9));
        // Half a turn of three items: 0, 90 and 180 degrees.
        let polar = Params::Polar { center: [0.0, 0.0], items: 3, fill_deg: 180.0, rotate: false };
        let t = polar.transforms([1.0, 0.0]);
        assert!(matches!(t[1], EntityTransform::Translate(d) if (d - glam::DVec3::new(-2.0, 0.0, 0.0)).length() < 1e-9));
        // A full turn of four items: 90 degree steps.
        let polar = Params::Polar { center: [0.0, 0.0], items: 4, fill_deg: 360.0, rotate: true };
        assert!(matches!(polar.transforms([1.0, 0.0])[0], EntityTransform::Rotate { angle_rad, .. } if (angle_rad - std::f64::consts::FRAC_PI_2).abs() < 1e-12));
    }
}
