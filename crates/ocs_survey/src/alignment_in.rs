//! An alignment as a design file describes it, before it is in a drawing:
//! what the reader of a format fills in and what the drawing's alignment
//! and profiles are made from. Coordinates are east, north.

/// What the horizontal alignment does at an inner vertex.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Corner {
    /// The straights meet at the vertex.
    Sharp,
    /// An arc of this radius, tangent to the straights either side.
    Arc(f64),
    /// Clothoids of these lengths either side of an arc of this radius.
    Spiral { spiral_in: f64, radius: f64, spiral_out: f64 },
    /// The segment from this vertex to the next is an arc through `mid`.
    ArcToNext { mid: [f64; 2] },
}

/// The vertical curve at an inner PVI.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Crest {
    None,
    Length(f64),
    Asymmetric { before: f64, after: f64 },
    Circular(f64),
}

/// From `along` (a distance from the alignment's start) the chainages run
/// on from `ahead`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StationEquation {
    pub along: f64,
    pub ahead: f64,
    pub increasing: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Profile {
    pub name: String,
    /// (chainage, level), chainages as the file has them.
    pub pvis: Vec<[f64; 2]>,
    /// One per inner PVI.
    pub curves: Vec<Crest>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Alignment {
    pub name: String,
    pub start_chainage: f64,
    pub equations: Vec<StationEquation>,
    pub vertices: Vec<[f64; 2]>,
    /// An alignment that starts on an arc: the middle of the arc from the
    /// first vertex to the second.
    pub first_arc: Option<[f64; 2]>,
    /// One per inner vertex.
    pub corners: Vec<Corner>,
    pub profiles: Vec<Profile>,
}
