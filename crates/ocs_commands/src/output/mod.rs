//! Drawing output through the renderer: plotting and printing, and the PDF,
//! SVG and DWF exports. It draws what the scene shows and writes it with the
//! file code, so it sits above both.

mod draw_order;
pub mod dwf_export;
pub mod geopdf_export;
pub mod multiplot;
mod jpeg_source;
#[cfg(test)]
mod named_plot_style_tests;
pub mod pdf_export;
mod pdf_underlay;
mod photo;
pub mod plot;
pub mod plot_stamp;
pub mod plot_device;
pub mod print_to_printer;
pub mod profile_print;
pub mod svg_clipboard;
pub mod svg_export;
pub mod windows_media;
pub mod wmf_export;
