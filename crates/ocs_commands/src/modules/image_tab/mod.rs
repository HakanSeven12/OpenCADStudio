//! Contextual "Image" ribbon tab, shown while only raster images are
//! selected: brightness, contrast and fade, the clipping boundary, showing
//! the image and its transparent pixels, and the frame. The tab is
//! `rtImageTab` in the customization file; every tool runs
//! `_IMAGETAB <action>`, which the app applies to the selected images. The
//! Adjust panel draws its sliders from the selection (`ui::ribbon::image_tab`).

/// The tab's module id.
pub const ID: &str = "image_tab";

/// What every tool of the tab starts with.
pub const VERB: &str = "_IMAGETAB";
