//! Solidcore records read from ACIS documents and written into them.

mod append;
#[cfg(test)]
mod append_tests;
mod lift;

pub use append::{append, append_polyline_wire, Unappendable, Written};
pub use lift::{lift, lift_body, lift_wire, rough_box, Lifted, Loss, WireSpan};
