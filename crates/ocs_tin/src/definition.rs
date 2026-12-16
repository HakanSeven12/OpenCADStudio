// Ported from acadrust (MPL-2.0), classes/civil/tin.rs; this file stays under MPL-2.0.
//! A surface's definition: the steps it is built from, in order. These are
//! the steps the build carries out; a drawing's other kinds of definition
//! (a point file's date, a snapshot, smoothing options as stored) reach the
//! build as [`TinOperation::Other`] and change nothing.

use crate::{BoundaryKind, Vector2, Vector3};

/// The boundary kinds, by the name the drawing gives them.
pub type TinBoundaryType = BoundaryKind;

/// Lines of a breakline, contour or boundary definition.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TinLines {
    /// The lines, each its points in order.
    pub polylines: Vec<Vec<Vector3>>,
    /// Arcs become chords no farther than this from the arc.
    pub mid_ordinate: f64,
    /// Supplementing: no segment longer than this (0: off).
    pub maximum_distance: f64,
    /// Weeding: vertices closer than this are dropped (0: off) ...
    pub weeding_distance: f64,
    /// ... unless the line turns more than this (degrees).
    pub weeding_angle: f64,
}

/// Breakline kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TinBreaklineType {
    Standard,
    Proximity,
    NonDestructive,
}

/// The elevation a standard or proximity breakline takes where it crosses
/// an earlier breakline (the surface build option of the same name).
/// `UseNone` keeps the earlier breakline and leaves the crossing segment
/// out; the others split both at the crossing with one shared vertex at
/// the earlier line's (`UseFirst`), the later line's (`UseLast`) or their
/// average (`UseAverage`) interpolated elevation there.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TinCrossingElevation {
    #[default]
    UseNone,
    UseFirst,
    UseLast,
    UseAverage,
}

/// One step of a surface definition.
#[derive(Debug, Clone, PartialEq)]
pub enum TinOperation {
    /// Points added to the surface.
    AddPoints(Vec<Vector3>),
    Breaklines(TinBreaklineType, TinLines),
    Contours(TinLines),
    Boundary {
        boundary_type: TinBoundaryType,
        /// The boundary cuts the triangles it crosses instead of dropping them.
        non_destructive: bool,
        lines: TinLines,
    },
    AddVertex(Vector3),
    /// The vertex at this plan position.
    DeleteVertex(Vector2),
    MoveVertex { from: Vector2, to: Vector2 },
    /// The vertex at `x, y` gets elevation `z`.
    VertexElevation(Vector3),
    /// The edge through this plan position.
    SwapEdge(Vector2),
    AddLine(Vector2, Vector2),
    /// The edge through this plan position.
    DeleteLine(Vector2),
    Raise(f64),
    /// Another surface pasted in; its triangles are handed to the build
    /// beside the definitions.
    PasteSurface,
    /// Points or lines copied from drawing objects (`object_type` 0 points,
    /// 1 lines); `maintain_edges` keeps the lines as triangle edges.
    DrawingObjects { object_type: i32, maintain_edges: bool, points: Vec<Vector3> },
    /// A step the build does not carry out.
    Other,
}

/// One definition of a surface.
#[derive(Debug, Clone, PartialEq)]
pub struct TinDefinition {
    pub operation: TinOperation,
}

impl From<TinOperation> for TinDefinition {
    fn from(operation: TinOperation) -> Self {
        TinDefinition { operation }
    }
}
