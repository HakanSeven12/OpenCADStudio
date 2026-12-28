//! The fit on made-up scenes whose answer is known. Every place, scan and
//! number here is made up.
//!
//! The long ones are left out of the normal run:
//! `cargo test --release -p ocs_cloud_align -- --ignored --test-threads=1`

mod adjust;
mod basics;
mod common;
mod honest;
mod known_move;
mod measure;
mod places;
mod places_answer;
mod proof;
mod scene;
mod steps;
mod timing;
mod watched;
