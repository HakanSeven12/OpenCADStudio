//! Open CAD Studio's fonts and text layout as a library: no window, no GPU
//! and no scene behind it, and no part of the program needed around it.
//!
//! - Fonts: the installed and downloaded ones ([`sysfont`], [`font_repo`]),
//!   shape and stroke fonts ([`shx`], [`lff`]), TrueType shaping
//!   ([`ttf_glyph`], [`web_font`]), which font draws for a name
//!   ([`font_name`], [`font_face`]) and the SDF glyph atlas ([`sdf_atlas`],
//!   [`glyph_quads`]).
//! - Layout: a one-line text ([`single_line`]) and an MTEXT
//!   ([`text_support::layout_mtext`]).
//!
//! The style can come from a drawing ([`text_support::resolve_text_style`]) or
//! be made by hand:
//!
//! ```
//! use ocs_text::text_support::{layout_mtext, MTextRenderOpts, MTextVAnchor, ResolvedTextStyle};
//!
//! let style = ResolvedTextStyle {
//!     font_name: "romans".into(),
//!     width_factor: 1.0,
//!     ..Default::default()
//! };
//! let layout = layout_mtext(&MTextRenderOpts {
//!     value: r"First line\P\LSecond\l line",
//!     insertion: [0.0; 3],
//!     height: 2.5,
//!     rect_w: 0.0,
//!     rotation: 0.0,
//!     style: &style,
//!     attach_h_anchor: 0.0,
//!     v_anchor: MTextVAnchor::Top,
//!     line_spacing_factor: 1.0,
//!     exact_line_spacing: false,
//!     rectangle_height: 0.0,
//!     vertical_text: false,
//!     want_glyph_boxes: false,
//!     break_long_words: false,
//!     columns: Default::default(),
//!     layer_color: None,
//! });
//! assert_eq!(layout.line_count, 2);
//! // The caller is told when a font of the text is nowhere and another drew,
//! // as the built-in `romans` does where `romans.shx` is not installed.
//! if layout.lacks_a_font {
//!     println!("drawn with a stand-in font");
//! }
//! // The pen strokes and fill triangles of each group, from its own origin.
//! for group in &layout.strokes {
//!     let (strokes, _fill) = group.outlines();
//!     assert!(!strokes.is_empty());
//! }
//! ```

pub mod font_face;
pub mod font_name;
pub mod font_repo;
pub mod glyph_quads;
pub mod known_fonts;
pub mod lff;
mod mtext_break;
pub mod mtext_columns;
#[cfg(test)]
mod mtext_layout_tests;
mod mtext_line;
pub mod mtext_run;
pub mod mtext_source;
mod mtext_tabs;
pub mod screen_palette;
pub mod sdf_atlas;
pub mod shape_files;
pub mod shx;
pub mod signs;
pub mod single_line;
pub mod strokes;
pub mod sysfont;
#[cfg(any(test, feature = "test-hooks"))]
pub mod test_font;
pub mod text_support;
pub mod ttf_glyph;
mod variable_font;
pub mod web_font;
