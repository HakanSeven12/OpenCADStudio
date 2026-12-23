//! The bulk density of the material, and the tonnes that come of it.

use super::params::MetresPerUnit;

/// The bulk density of a material: the tonnes in a cubic metre of it.
///
/// The density is a setting of the surveyor, because every material has
/// its own: sand, gravel and crushed rock do not weigh the same.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct BulkDensity(f64);

impl BulkDensity {
    /// # Panics
    /// Panics when the value is zero, negative or not a number.
    pub fn new(value: f64) -> Self {
        assert!(
            value.is_finite() && value > 0.0,
            "BulkDensity has to be a positive number"
        );
        Self(value)
    }

    /// The value in tonnes per cubic metre.
    pub fn get(self) -> f64 {
        self.0
    }

    /// The tonnes of a volume given in the units of the drawing.
    pub fn tonnes(self, volume: f64, unit: MetresPerUnit) -> f64 {
        volume * unit.get().powi(3) * self.0
    }
}
