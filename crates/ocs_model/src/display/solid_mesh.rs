//! A boundary representation tessellated for display at a chosen tolerance.

use ocs_solid::model::{self, Brep};

/// What a display mesh shows: the facet angle, the chordal deflection, the isoline counts, and
/// whether they are a surface's own U/V lines (`Some`, with whether planes get them too) or a
/// solid's (`None`), spaced as the drawing's isoline setting spaces them.
#[derive(Clone, Copy, Debug)]
pub struct DisplayTolerance {
    pub angle: f64,
    pub chord: Option<f64>,
    pub isolines: [usize; 2],
    pub planar_isolines: Option<bool>,
}

/// The display mesh of `brep`.
pub fn tessellate(brep: &Brep, tolerance: DisplayTolerance) -> Option<ocs_solid::display::RecordMesh> {
    let display = ocs_solid::display::Display {
        angle: tolerance.angle,
        chord: tolerance.chord,
        isolines: tolerance.isolines,
        planar_isolines: tolerance.planar_isolines.unwrap_or(false),
        solid_isolines: tolerance.planar_isolines.is_none(),
    };
    ocs_solid::display::mesh(brep, &display, model::size(brep)).ok()
}

impl DisplayTolerance {
    pub fn new(angle: f64) -> Self {
        Self {
            angle,
            chord: None,
            isolines: [0; 2],
            planar_isolines: Some(false),
        }
    }

    /// With a body's isolines: a surface's own U/V counts and planar switch, or
    /// (`planar_isolines` `None`) a solid's.
    pub fn with_isolines(mut self, isolines: [usize; 2], planar_isolines: Option<bool>) -> Self {
        self.isolines = isolines;
        self.planar_isolines = planar_isolines;
        self
    }

    pub fn with_chord(mut self, chord: Option<f64>) -> Self {
        self.chord = chord.filter(|c| c.is_finite() && *c > 0.0);
        self
    }
}
