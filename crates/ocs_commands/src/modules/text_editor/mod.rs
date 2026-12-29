//! Contextual "Text Editor" ribbon tab, shown while a multiline text is edited
//! in place: style, character formatting, paragraphs, inserts, spelling,
//! tools and editor options. Every tool runs `_MTED <action>`, which the app
//! hands to the open editor. The Style and Formatting panels draw their lists
//! and number boxes from the editor itself (`ui::ribbon::text_editor`).

/// The tab's module id.
pub const ID: &str = "text_editor";

