//! The libraries a drawing draws from, as this application ships and reads
//! them: linetypes, hatch patterns, plot style tables, paper sizes, visual
//! styles, coordinate systems and drawing units. Reading and writing drawing
//! files is `io`; drawing them is `scene`.

pub mod crs;
#[cfg(test)]
mod linetype_imperial_tests;
pub mod linetypes;
pub mod live_map;
pub mod paper_catalog;
pub mod patterns;
pub mod plot_style;
pub mod symbol_name;
pub mod units;
pub mod visual_styles;
