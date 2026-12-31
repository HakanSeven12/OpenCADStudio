//! Fits one laser scan onto others that are already placed, cloud to cloud.
//!
//! The user picks a few points for a rough start ([`points_fit`]); the fine
//! fit ([`fine_fit`]) then works on the overlap of the clouds. Its answer is
//! one of: found, found but loose in a named direction, ambiguous (the scan
//! fits at several places and the clouds do not show which), or refused. It
//! looks for those other places itself ([`positions`]) and compares them by
//! what stands in air another scanner looked through ([`see_through`]).
//!
//! Scans that are placed can be adjusted all together ([`adjust`]), so that a
//! round of scans closes; what does not agree is named.
//!
//! A cloud can also be measured against faces ([`compare`]), such as the
//! triangles of a surface ([`faces`]) or closed bodies ([`bodies`]).
//!
//! A cloud can be weeded to a spacing, with edges kept finer ([`weed`]).
//!
//! Every distance, share and accuracy is handed in by the caller; none has a
//! default here. The crate works on plain numbers and knows nothing of the
//! drawing.

pub mod adjust;
pub mod bodies;
pub mod cloud;
pub mod compare;
pub mod error;
pub mod faces;
pub mod fine_fit;
mod hold;
pub mod math;
pub mod points_fit;
pub mod positions;
pub mod see_through;
mod solid;
pub mod watch;
pub mod weed;

pub use error::{AlignError, ErrorKind, Result};
