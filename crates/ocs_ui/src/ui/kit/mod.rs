//! The UI kit: the widgets the palettes, menus, dropdowns, ribbon lists,
//! command line and tooltips are built from, so they share one look (the
//! Properties palette's) and nothing styles a row, a bar, a field or a menu
//! by hand.
//!
//! A palette is the same stack, top to bottom; every band but the title bar
//! and the content is optional:
//!
//! | Band | Widget |
//! |---|---|
//! | Title bar | [`crate::ui::dock::title_bar_with`] |
//! | Toolbar | [`toolbar`] |
//! | Selector / search | [`select_box`], [`search_field`], [`dropdown`] |
//! | Tabs | [`tabs`] |
//! | Content | property grid ([`row_view`]), list ([`list_row`] under a [`column_header`]), tree ([`tree_row`]), cards ([`card_grid`]) or a canvas of its own |
//! | Category bars | [`category_bar`] |
//! | Scroll area | [`scroll_area`] |
//! | Empty state | [`empty_state`] |
//! | Footer | [`footer`] |
//! | Frame | [`palette`], [`band`], [`crate::ui::dock::SplitterGrip`] |
//! | Menus, tooltips | [`crate::ui::kit::menu`], [`tooltip`] |
//!
//! That stack is for palettes. Windows (popovers, dialogs) are built from
//! [`form`] instead: labels and controls straight on the surface, no grid
//! lines or cell backgrounds, label and control each half a row. Palettes
//! use `grid.rs`, windows `form.rs`.
//!
//! Dropdowns are [`dropdown`] (a field-style head over a list as wide as
//! its longest option); menus are [`menu`], whose frame
//! ([`menu::frame_style`], [`menu::inset`]) every popup list shares.
//!
//! Rules for code built on the kit:
//!
//! - Colours come from [`crate::ui::style::chrome`] (`surface` and
//!   `surface_raised` for palette and field backgrounds), never from
//!   `theme.palette()` or a literal colour.
//! - Text sizes come from [`crate::ui::style::text`]; sizes from
//!   [`crate::ui::style::kit_metrics`] (imported as `km`), or
//!   `ribbon_metrics` / `start_metrics` for the ribbon and the Start page.
//! - Drawn lines are [`crate::ui::style::kit_metrics::line`], one physical
//!   pixel.
//! - Context menus press their rows through a `mouse_area`: a menu overlay
//!   is rebuilt every view pass and a button would lose its press.
//! - `docs/ui/audit_counts.sh` counts generic colours and literal sizes in
//!   the kit's users; CI reports a file that goes above its baseline in
//!   `docs/ui/audit_counts.txt`, and the baseline only goes down.
//! - Icons in `assets/icons/` follow `docs/ui/icon-spec.md`: sizes, pixel
//!   grid, source colours and what the SVG may contain.

mod dashed;
mod dropdown;
mod field;
pub mod form;
mod frame;
mod guides;
mod grid;
mod inert;
mod list;
mod look;
mod marked;
pub mod menu;
mod press;
mod right_press;
mod side_scroll;
mod status;
mod stepped;
mod tabs;
mod toolbar;
mod tooltip;
mod tree;
mod tree_frame;
mod undoing;

pub use dashed::*;
pub use dropdown::*;
pub use field::*;
pub use frame::*;
pub use grid::*;
pub use inert::{inert, pick_target, pick_target_opening, show_picked_target};
pub use list::*;
pub use look::*;
pub use marked::{marked, with_buttons};
pub use press::*;
pub use right_press::right_press;
pub use side_scroll::*;
pub use status::*;
pub use stepped::*;
pub use tabs::*;
pub use toolbar::*;
pub use tooltip::*;
pub use tree::*;
pub use guides::Guides;
pub use undoing::*;
