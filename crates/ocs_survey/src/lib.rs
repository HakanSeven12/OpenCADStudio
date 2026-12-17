//! Survey reports and exports for Open CAD Studio, with no knowledge of
//! the drawing: conformance reports of as-built shots against the design
//! ([`conform`], #4776), the machine-control export ([`mc_export`]) and the
//! alignments of a LandXML file ([`landxml_read`]).

pub mod alignment_in;
pub mod conform;
pub mod landxml_read;
pub mod mc_export;
