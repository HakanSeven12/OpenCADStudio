// Draw module — Draw, Modify, Annotation and Layer tools.

pub mod changelog;
pub mod clipboard;
pub mod defaults;
pub mod donate;
// The Draw panel of the Draw tab, beside its Modify and Layers panels.
#[allow(clippy::module_inception)]
pub mod draw;
pub mod fence;
pub mod groups;
pub mod inquiry;
pub mod layers;
pub mod modify;
pub mod properties;
pub mod report;
pub mod select;
pub mod units;

#[cfg(test)]
mod length_readout_tests;
#[cfg(test)]
mod prompt_units_tests;


