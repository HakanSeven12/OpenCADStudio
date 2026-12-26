//! What the drawing knows of how a point cloud was placed: whether it is on
//! the survey's coordinates (fixed) or still to be placed (floating), whether
//! its plan is at the scale of the grid, and the factor that took it there.
//!
//! It is XDATA of the cloud under an application name of its own, so other
//! programs still see an ordinary point cloud. A cloud without it is taken as
//! georeferenced and scaled: what attaching with both boxes ticked says, which
//! writes nothing.

use document::entities::EntityCommon;
use document::xdata::XDataValue;

/// The application name of the state.
pub const APP: &str = "OCS_POINTCLOUD_STATE";

const VERSION: i16 = 1;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CloudState {
    /// On the coordinates of the survey: listed under Fixed, else Floating.
    pub georeferenced: bool,
    /// Its plan is at the scale of the grid.
    pub scaled: bool,
    /// The factor its plan was multiplied by when it was attached.
    pub factor: f64,
    /// The height (drawing units) the factor was worked out with; none when
    /// the factor was typed or is 1.
    pub height: Option<f64>,
}

impl Default for CloudState {
    fn default() -> Self {
        Self { georeferenced: true, scaled: true, factor: 1.0, height: None }
    }
}

impl CloudState {
    /// The state an entity carries.
    pub fn of(common: &EntityCommon) -> Self {
        let read = || {
            let record = common.extended_data.get_record(APP)?;
            match record.values.as_slice() {
                [XDataValue::Integer16(VERSION), XDataValue::Integer16(georeferenced), XDataValue::Integer16(scaled), XDataValue::Real(factor), rest @ ..] => {
                    Some(Self {
                        georeferenced: *georeferenced != 0,
                        scaled: *scaled != 0,
                        factor: *factor,
                        height: match rest.first() {
                            Some(XDataValue::Real(height)) => Some(*height),
                            _ => None,
                        },
                    })
                }
                _ => None,
            }
        };
        read().unwrap_or_default()
    }

    /// Writes the state on an entity of the document; the default one is no
    /// XDATA at all.
    pub fn write(&self, document: &mut document::Document, handle: document::Handle) {
        let values = (*self != Self::default()).then(|| {
            let mut values = vec![
                XDataValue::Integer16(VERSION),
                XDataValue::Integer16(i16::from(self.georeferenced)),
                XDataValue::Integer16(i16::from(self.scaled)),
                XDataValue::Real(self.factor),
            ];
            values.extend(self.height.map(XDataValue::Real));
            values
        });
        super::dispatch::set_entity_xdata(document, handle, APP, values);
    }
}
