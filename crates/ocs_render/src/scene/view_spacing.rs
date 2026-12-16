//! The snap and grid spacing of a view, which the drawing keeps for each
//! viewport: the VPORT record of a model pane, the entity of a layout
//! viewport.

/// SNAPUNIT, GRIDUNIT and GRIDMAJOR of one view, always usable: positive
/// spacings and a major line every 2 to 100 lines.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewSpacing {
    pub snap: [f64; 2],
    pub grid: [f64; 2],
    pub major_every: u32,
}

impl Default for ViewSpacing {
    /// The metric default: a new drawing is metric.
    fn default() -> Self {
        Self::of_units(true)
    }
}

impl ViewSpacing {
    /// The spacing of the reference's new drawing: 10 in a metric drawing,
    /// 1/2" in an imperial one.
    pub fn of_units(metric: bool) -> Self {
        let spacing = if metric { 10.0 } else { 0.5 };
        Self {
            snap: [spacing; 2],
            grid: [spacing; 2],
            major_every: 5,
        }
    }

    /// The spacing a drawing stores. A grid spacing of 0 follows the snap
    /// spacing. A snap spacing or a major-line count that cannot be used
    /// takes the default of the drawing's units.
    pub fn from_stored(snap: [f64; 2], grid: [f64; 2], major: i16, metric: bool) -> Self {
        let default = Self::of_units(metric);
        let usable = |value: f64, other: f64| {
            if value.is_finite() && value > 0.0 && value <= 1e9 {
                value
            } else {
                other
            }
        };
        let snap = [
            usable(snap[0], default.snap[0]),
            usable(snap[1], default.snap[1]),
        ];
        Self {
            snap,
            grid: [usable(grid[0], snap[0]), usable(grid[1], snap[1])],
            major_every: match major {
                2..=100 => major as u32,
                _ => default.major_every,
            },
        }
    }

    pub(super) fn of_vport(vport: &document::tables::VPort, metric: bool) -> Self {
        Self::from_stored(
            [vport.snap_spacing.x, vport.snap_spacing.y],
            [vport.grid_spacing.x, vport.grid_spacing.y],
            vport.grid_major,
            metric,
        )
    }

    pub(super) fn of_viewport(viewport: &document::entities::Viewport, metric: bool) -> Self {
        Self::from_stored(
            [viewport.snap_spacing.x, viewport.snap_spacing.y],
            [viewport.grid_spacing.x, viewport.grid_spacing.y],
            viewport.grid_major,
            metric,
        )
    }

    /// Writes the spacing into a VPORT record. A record that already gives
    /// this spacing keeps its own values, such as a grid spacing of 0.
    pub(super) fn store_in_vport(&self, vport: &mut document::tables::VPort, metric: bool) {
        if Self::of_vport(vport, metric) == *self {
            return;
        }
        vport.snap_spacing = document::types::Vector2::new(self.snap[0], self.snap[1]);
        vport.grid_spacing = document::types::Vector2::new(self.grid[0], self.grid[1]);
        vport.grid_major = self.major_every as i16;
    }

    /// As [`Self::store_in_vport`], for a layout viewport.
    pub(super) fn store_in_viewport(
        &self,
        viewport: &mut document::entities::Viewport,
        metric: bool,
    ) {
        if Self::of_viewport(viewport, metric) == *self {
            return;
        }
        viewport.snap_spacing = document::types::Vector3::new(self.snap[0], self.snap[1], 0.0);
        viewport.grid_spacing = document::types::Vector3::new(self.grid[0], self.grid[1], 0.0);
        viewport.grid_major = self.major_every as i16;
    }
}

#[cfg(test)]
#[path = "view_spacing_tests.rs"]
mod tests;
