//! Survey data reduction for Open CAD Studio (#4613).
//!
//! Pure logic, testable without a drawing: the survey model and the
//! readers of controller files. The OCS commands sit on top and put the
//! resulting COGO points in the drawing; the observations themselves stay
//! outside it, in the controller file as it came in.
//!
//! Stage 1 reads the reduced points of a Trimble JobXML file
//! ([`jobxml::read`]); stage 2 its raw observations and their reduction
//! ([`observations`], [`reduce`]); stage 3 the least squares adjustment of
//! a network of them and its report ([`adjust`]). Trimble feature
//! libraries are read by [`fxl`] (#4698). Conformance reports of as-built
//! shots against the design are [`conform`] (#4776).

pub mod adjust;
pub mod conform;
pub mod da12_read;
pub mod fxl;
pub mod geodesy;
pub mod jobxml;
pub mod mc_export;
pub mod model;
pub mod observations;
pub mod reduce;

pub use model::{Attribute, Feature, PointSource, Precision, SurveyJob, SurveyPoint};
