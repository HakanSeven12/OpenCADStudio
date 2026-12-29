//! Ribbon tools for persistent geometric and dimensional constraints.
//! Commands collect their input here; the scene stores and re-solves the
//! resulting constraints through the geometry kernel.

mod coincident;
mod concentric;
mod constraint_bar;
mod dim_constraint;
#[path = "equal.rs"]
mod equal_command;
mod equal_distance;
#[path = "fixed.rs"]
mod fixed_command;
mod geom_constraint;
#[path = "horizontal.rs"]
mod horizontal_command;
mod parameters_cli;
#[path = "perpendicular.rs"]
mod perpendicular_command;
mod point_on_entity;
mod smooth;
#[path = "symmetric.rs"]
mod symmetric_command;
#[path = "tangent.rs"]
mod tangent_command;
mod tools;
mod value;
pub use coincident::CoincidentConstraintCommand;
pub use concentric::ConcentricConstraintCommand;
pub use constraint_bar::ConstraintBarOptionCommand;
pub use dim_constraint::{
    ConstraintFormCommand, DimConstraintAxis, DimConstraintCommand, DimConstraintMenuCommand,
    DimensionValueCommand,
};
pub use equal_command::EqualConstraintCommand;
pub use equal_distance::EqualDistanceConstraintCommand;
pub use fixed_command::FixConstraintCommand;
pub use geom_constraint::GeomConstraintCommand;
pub use horizontal_command::HorizontalConstraintCommand;
pub use parameters_cli::ParametersCliCommand;
pub use perpendicular_command::{PerpendicularConstraintCommand, PerpendicularPick};
pub use point_on_entity::PointOnEntityConstraintCommand;
pub use smooth::SmoothConstraintCommand;
pub use symmetric_command::SymmetricConstraintCommand;
pub use tangent_command::TangentConstraintCommand;
pub use value::{DistanceConstraintCommand, DistanceMode};

inventory::submit!(crate::command::CommandRegistration {
    names: &[
        "AUTOCONSTRAIN",
        "CONSTRAINTSETTINGS",
        "GCSMOOTH",
        "GCSHOW",
        "GCHIDE",
        "GCRESET",
        "GCSHOWALL",
        "GCHIDEALL",
        "DCSHOW",
        "DCHIDE",
        "DCSHOWALL",
        "DCHIDEALL",
        "DCCONVERT",
        "DELCONSTRAINT",
        "DIMCONSTRAINT",
        "DCFORM",
        "-PARAMETERS",
    ]
});

