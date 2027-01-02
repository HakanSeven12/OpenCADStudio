//! The dimension style window: manager, New, Modify / Override, Compare.
//!
//! The window is one transaction: Set Current, a new or renamed style,
//! Delete, Modify's OK and Override's OK change the drawing live, and
//! closing the window keeps them as one undo step. Modify, New and Override
//! edit a draft that only OK writes back.

use crate::app::{Message, ModalKind, OpenCADStudio, StyleKind};
use crate::scene::creation_style::{dim_style_extras, set_dim_style_extras, DimStyleExtras};
use crate::entities::dim_override;
use crate::tr;
use crate::ui::style::dimstyle::{
    self as ui, alt_below, center_mode, field_id, field_tab, lineweight_value,
    CompareRow, CompareState, CreateDraft, DraftNames, DsMsg, Edit, Mode, Notice, Pick,
    PreviewArrows, PreviewTexts, StyleRow, View, OTHER,
};
use crate::ui::style::mleaderstyle::{trim_number, LinetypeRow, LoadDraft, ReloadAsk};
use document::entities::{Dimension, DimensionAligned, DimensionAngular3Pt, DimensionRadius};
use document::tables::DimStyle;
use document::types::{Color as AcadColor, Vector3};
use document::{Document, Handle};
use iced::Task;
use crate::ui::messages::ColorWindowMsg;

/// The characters a style name may not hold.
pub(crate) fn unsupported_name(name: &str) -> bool {
    name.trim().is_empty()
        || name.chars().any(|c| {
            matches!(
                c,
                '\\' | '<' | '>' | '/' | '?' | '"' | ':' | ';' | '*' | '|' | ',' | '=' | '`'
            )
        })
}

fn is_xref(style: &DimStyle) -> bool {
    style.xref_dependent || style.name.contains('|')
}

/// The style family member a "Use for" choice makes: the parent's name with
/// the dimension type's suffix.
fn family_suffix(use_for: u8) -> &'static str {
    match use_for {
        1 => "$0",
        2 => "$2",
        3 => "$4",
        4 => "$3",
        5 => "$6",
        _ => "$7",
    }
}

/// The name a linetype handle reads as in the lists.
fn linetype_name(doc: &Document, handle: Handle) -> String {
    if handle.is_null() {
        return "ByBlock".to_string();
    }
    doc.line_types
        .iter()
        .find(|lt| lt.handle == handle)
        .map(|lt| lt.name.clone())
        .unwrap_or_else(|| "ByBlock".to_string())
}

/// The linetype a list name selects: ByBlock is no linetype of its own.
fn linetype_handle(doc: &Document, name: &str) -> Handle {
    if name.eq_ignore_ascii_case("ByBlock") {
        return Handle::NULL;
    }
    doc.line_types
        .iter()
        .find(|lt| lt.name.eq_ignore_ascii_case(name))
        .map(|lt| lt.handle)
        .unwrap_or(Handle::NULL)
}

fn text_style_name(doc: &Document, style: &DimStyle) -> String {
    doc.text_styles
        .iter()
        .find(|t| t.handle == style.dimtxsty_handle && !style.dimtxsty_handle.is_null())
        .map(|t| t.name.clone())
        .unwrap_or_else(|| {
            if style.dimtxsty.is_empty() {
                "Standard".to_string()
            } else {
                style.dimtxsty.clone()
            }
        })
}

/// Fill the typed fields of a settings face from `style`.
fn texts_of(style: &DimStyle, extras: DimStyleExtras) -> Vec<(&'static str, String)> {
    let (prefix, suffix) = split_template(&style.dimpost.replace("\\X", ""), "<>");
    let (alt_prefix, alt_suffix) = split_template(&style.dimapost, "[]");
    vec![
        ("dimdle", trim_number(style.dimdle)),
        ("dimdli", trim_number(style.dimdli)),
        ("dimexe", trim_number(style.dimexe)),
        ("dimexo", trim_number(style.dimexo)),
        ("dimfxl", trim_number(style.dimfxl)),
        ("dimasz", trim_number(style.dimasz)),
        ("dimcen", trim_number(style.dimcen.abs())),
        ("dimbreak", trim_number(extras.break_size)),
        ("dimjogang", trim_number(style.dimjogang.to_degrees())),
        ("dimjag", trim_number(extras.jog_height)),
        ("dimtxt", trim_number(style.dimtxt)),
        ("dimtfac", trim_number(style.dimtfac)),
        ("dimgap", trim_number(style.dimgap.abs())),
        ("dimscale", trim_number(style.dimscale)),
        ("dimrnd", trim_number(style.dimrnd)),
        ("prefix", prefix),
        ("suffix", suffix),
        ("dimlfac", trim_number(style.dimlfac.abs())),
        ("dimmzf", trim_number(style.dimmzf)),
        ("dimmzs", style.dimmzs.clone()),
        ("dimaltf", trim_number(style.dimaltf)),
        ("dimaltrnd", trim_number(style.dimaltrnd)),
        ("alt_prefix", alt_prefix),
        ("alt_suffix", alt_suffix),
        ("dimaltmzf", trim_number(style.dimaltmzf)),
        ("dimaltmzs", style.dimaltmzs.clone()),
        ("dimtp", trim_number(style.dimtp)),
        ("dimtm", trim_number(style.dimtm)),
    ]
}

/// Prefix and suffix around `marker`; a template without one is a suffix.
fn split_template(template: &str, marker: &str) -> (String, String) {
    match template.split_once(marker) {
        Some((prefix, suffix)) => (prefix.to_string(), suffix.to_string()),
        None => (String::new(), template.to_string()),
    }
}

fn join_template(prefix: &str, suffix: &str, marker: &str) -> String {
    if prefix.is_empty() {
        suffix.to_string()
    } else {
        format!("{prefix}{marker}{suffix}")
    }
}

/// The variables Compare lists: description key, variable, group code.
const COMPARE_VARS: &[(&str, &str, i16)] = &[
    ("cmp-alt-precision", "DIMALTD", dim_override::DIMALTD),
    ("cmp-alt-post", "DIMAPOST", dim_override::DIMAPOST),
    ("cmp-alt-round", "DIMALTRND", dim_override::DIMALTRND),
    ("cmp-alt-scale", "DIMALTF", dim_override::DIMALTF),
    ("cmp-alt-tol-precision", "DIMALTTD", dim_override::DIMALTTD),
    ("cmp-alt-tol-zeroes", "DIMALTTZ", dim_override::DIMALTTZ),
    ("cmp-alt-units", "DIMALTU", dim_override::DIMALTU),
    ("cmp-alt-zero-factor", "DIMALTMZF", dim_override::DIMALTMZF),
    ("cmp-alt-zero-suffix", "DIMALTMZS", dim_override::DIMALTMZS),
    ("cmp-alt-zeroes", "DIMALTZ", dim_override::DIMALTZ),
    ("cmp-alternate", "DIMALT", dim_override::DIMALT),
    ("cmp-angle-format", "DIMAUNIT", dim_override::DIMAUNIT),
    ("cmp-angle-precision", "DIMADEC", dim_override::DIMADEC),
    ("cmp-angle-zeroes", "DIMAZIN", dim_override::DIMAZIN),
    ("cmp-arc-symbol", "DIMARCSYM", dim_override::DIMARCSYM),
    ("cmp-arrow", "DIMBLK", dim_override::DIMBLK),
    ("cmp-arrow1", "DIMBLK1", dim_override::DIMBLK1),
    ("cmp-arrow2", "DIMBLK2", dim_override::DIMBLK2),
    ("cmp-arrow-size", "DIMASZ", dim_override::DIMASZ),
    ("cmp-center", "DIMCEN", dim_override::DIMCEN),
    ("cmp-separator", "DIMDSEP", dim_override::DIMDSEP),
    ("cmp-dim-color", "DIMCLRD", dim_override::DIMCLRD),
    ("cmp-dim-ext", "DIMDLE", dim_override::DIMDLE),
    ("cmp-dim-forced", "DIMTOFL", dim_override::DIMTOFL),
    ("cmp-dim-linetype", "DIMLTYPE", dim_override::DIMLTYPE),
    ("cmp-dim-lineweight", "DIMLWD", dim_override::DIMLWD),
    ("cmp-dim-spacing", "DIMDLI", dim_override::DIMDLI),
    ("cmp-ext1-linetype", "DIMLTEX1", dim_override::DIMLTEX1),
    ("cmp-ext2-linetype", "DIMLTEX2", dim_override::DIMLTEX2),
    ("cmp-ext-color", "DIMCLRE", dim_override::DIMCLRE),
    ("cmp-ext-extension", "DIMEXE", dim_override::DIMEXE),
    ("cmp-ext-lineweight", "DIMLWE", dim_override::DIMLWE),
    ("cmp-ext-offset", "DIMEXO", dim_override::DIMEXO),
    ("cmp-fit", "DIMATFIT", dim_override::DIMATFIT),
    ("cmp-text-movement", "DIMTMOVE", dim_override::DIMTMOVE),
    ("cmp-fixed-on", "DIMFXLON", dim_override::DIMFXLON),
    ("cmp-fixed-length", "DIMFXL", dim_override::DIMFXL),
    ("cmp-fraction", "DIMFRAC", dim_override::DIMFRAC),
    ("cmp-jog-angle", "DIMJOGANG", dim_override::DIMJOGANG),
    ("cmp-leader-arrow", "DIMLDRBLK", dim_override::DIMLDRBLK),
    ("cmp-length-scale", "DIMLFAC", dim_override::DIMLFAC),
    ("cmp-length-units", "DIMLUNIT", dim_override::DIMLUNIT),
    ("cmp-no-dim1", "DIMSD1", dim_override::DIMSD1),
    ("cmp-no-dim2", "DIMSD2", dim_override::DIMSD2),
    ("cmp-no-outside", "DIMSOXD", dim_override::DIMSOXD),
    ("cmp-no-ext1", "DIMSE1", dim_override::DIMSE1),
    ("cmp-no-ext2", "DIMSE2", dim_override::DIMSE2),
    ("cmp-scale", "DIMSCALE", dim_override::DIMSCALE),
    ("cmp-precision", "DIMDEC", dim_override::DIMDEC),
    ("cmp-round", "DIMRND", dim_override::DIMRND),
    ("cmp-separate", "DIMSAH", dim_override::DIMSAH),
    ("cmp-fill-color", "DIMTFILLCLR", dim_override::DIMTFILLCLR),
    ("cmp-fill", "DIMTFILL", dim_override::DIMTFILL),
    ("cmp-text-color", "DIMCLRT", dim_override::DIMCLRT),
    ("cmp-text-direction", "DIMTXTDIRECTION", dim_override::DIMTXTDIRECTION),
    ("cmp-text-height", "DIMTXT", dim_override::DIMTXT),
    ("cmp-text-inside", "DIMTIX", dim_override::DIMTIX),
    ("cmp-inside-align", "DIMTIH", dim_override::DIMTIH),
    ("cmp-text-offset", "DIMGAP", dim_override::DIMGAP),
    ("cmp-outside-align", "DIMTOH", dim_override::DIMTOH),
    ("cmp-pos-hor", "DIMJUST", dim_override::DIMJUST),
    ("cmp-pos-vert", "DIMTAD", dim_override::DIMTAD),
    ("cmp-post", "DIMPOST", dim_override::DIMPOST),
    ("cmp-text-style", "DIMTXSTY", dim_override::DIMTXSTY),
    ("cmp-tol-lower", "DIMTM", dim_override::DIMTM),
    ("cmp-tol-upper", "DIMTP", dim_override::DIMTP),
    ("cmp-tol-deviation", "DIMTOL", dim_override::DIMTOL),
    ("cmp-tol-limits", "DIMLIM", dim_override::DIMLIM),
    ("cmp-tol-vert", "DIMTOLJ", dim_override::DIMTOLJ),
    ("cmp-tol-precision", "DIMTDEC", dim_override::DIMTDEC),
    ("cmp-tol-scale", "DIMTFAC", dim_override::DIMTFAC),
    ("cmp-tol-zeroes", "DIMTZIN", dim_override::DIMTZIN),
    ("cmp-zero-factor", "DIMMZF", dim_override::DIMMZF),
    ("cmp-zero-suffix", "DIMMZS", dim_override::DIMMZS),
    ("cmp-zeroes", "DIMZIN", dim_override::DIMZIN),
];

fn compare_description(key: &str) -> String {
    crate::i18n::format_attribute("dim-style", key, &[]).unwrap_or_else(|| key.to_string())
}

/// How Compare writes `variable` of `style`.
fn compare_value(doc: &Document, style: &DimStyle, variable: &str) -> String {
    let real = |v: f64| format!("{v:.4}");
    let on_off = |v: bool| {
        if v {
            tr!("dim-style", "on")
        } else {
            tr!("dim-style", "off")
        }
    };
    let color = |index: i16, true_color: Option<AcadColor>| match (index, true_color) {
        (_, Some(AcadColor::Rgb { r, g, b })) => format!("{r},{g},{b}"),
        (0, _) => "BYBLOCK".to_string(),
        (256, _) => "BYLAYER".to_string(),
        (i, _) => i.to_string(),
    };
    let block = |handle: Handle| {
        if handle.is_null() {
            return "ClosedFilled".to_string();
        }
        doc.block_records
            .iter()
            .find(|b| b.handle == handle)
            .map(|b| b.name.trim_start_matches('_').to_string())
            .unwrap_or_else(|| "ClosedFilled".to_string())
    };
    let linetype = |handle: Handle| linetype_name(doc, handle).to_uppercase();
    match variable {
        "DIMALTD" => style.dimaltd.to_string(),
        "DIMAPOST" => style.dimapost.clone(),
        "DIMALTRND" => real(style.dimaltrnd),
        "DIMALTF" => real(style.dimaltf),
        "DIMALTTD" => style.dimalttd.to_string(),
        "DIMALTTZ" => style.dimalttz.to_string(),
        "DIMALTU" => style.dimaltu.to_string(),
        "DIMALTMZF" => real(style.dimaltmzf),
        "DIMALTMZS" => style.dimaltmzs.clone(),
        "DIMALTZ" => style.dimaltz.to_string(),
        "DIMALT" => on_off(style.dimalt),
        "DIMAUNIT" => style.dimaunit.to_string(),
        "DIMADEC" => style.dimadec.to_string(),
        "DIMAZIN" => style.dimazin.to_string(),
        "DIMARCSYM" => style.dimarcsym.to_string(),
        "DIMBLK" => block(style.dimblk),
        "DIMBLK1" => block(style.dimblk1),
        "DIMBLK2" => block(style.dimblk2),
        "DIMASZ" => real(style.dimasz),
        "DIMCEN" => real(style.dimcen),
        "DIMDSEP" => char::from_u32(style.dimdsep as u32)
            .map(String::from)
            .unwrap_or_default(),
        "DIMCLRD" => color(style.dimclrd, style.dimclrd_true_color),
        "DIMDLE" => real(style.dimdle),
        "DIMTOFL" => on_off(style.dimtofl),
        "DIMLTYPE" => linetype(style.dimltex_handle),
        "DIMLWD" => style.dimlwd.to_string(),
        "DIMDLI" => real(style.dimdli),
        "DIMLTEX1" => linetype(style.dimltex1_handle),
        "DIMLTEX2" => linetype(style.dimltex2_handle),
        "DIMCLRE" => color(style.dimclre, style.dimclre_true_color),
        "DIMEXE" => real(style.dimexe),
        "DIMLWE" => style.dimlwe.to_string(),
        "DIMEXO" => real(style.dimexo),
        "DIMATFIT" => style.dimatfit.to_string(),
        "DIMTMOVE" => style.dimtmove.to_string(),
        "DIMFXLON" => on_off(style.dimfxlon),
        "DIMFXL" => real(style.dimfxl),
        "DIMFRAC" => style.dimfrac.to_string(),
        "DIMJOGANG" => trim_number(style.dimjogang.to_degrees()),
        "DIMLDRBLK" => block(style.dimldrblk),
        "DIMLFAC" => real(style.dimlfac),
        "DIMLUNIT" => style.dimlunit.to_string(),
        "DIMSD1" => on_off(style.dimsd1),
        "DIMSD2" => on_off(style.dimsd2),
        "DIMSOXD" => on_off(style.dimsoxd),
        "DIMSE1" => on_off(style.dimse1),
        "DIMSE2" => on_off(style.dimse2),
        "DIMSCALE" => real(style.dimscale),
        "DIMDEC" => style.dimdec.to_string(),
        "DIMRND" => real(style.dimrnd),
        "DIMSAH" => on_off(style.dimsah),
        "DIMTFILLCLR" => color(style.dimtfillclr, style.dimtfillclr_true_color),
        "DIMTFILL" => style.dimtfill.to_string(),
        "DIMCLRT" => color(style.dimclrt, style.dimclrt_true_color),
        "DIMTXTDIRECTION" => on_off(style.dimtxtdirection),
        "DIMTXT" => real(style.dimtxt),
        "DIMTIX" => on_off(style.dimtix),
        "DIMTIH" => on_off(style.dimtih),
        "DIMGAP" => real(style.dimgap),
        "DIMTOH" => on_off(style.dimtoh),
        "DIMJUST" => style.dimjust.to_string(),
        "DIMTAD" => style.dimtad.to_string(),
        "DIMPOST" => style.dimpost.clone(),
        "DIMTXSTY" => text_style_name(doc, style),
        "DIMTM" => real(style.dimtm),
        "DIMTP" => real(style.dimtp),
        "DIMTOL" => on_off(style.dimtol),
        "DIMLIM" => on_off(style.dimlim),
        "DIMTOLJ" => style.dimtolj.to_string(),
        "DIMTDEC" => style.dimtdec.to_string(),
        "DIMTFAC" => real(style.dimtfac),
        "DIMTZIN" => style.dimtzin.to_string(),
        "DIMMZF" => real(style.dimmzf),
        "DIMMZS" => style.dimmzs.clone(),
        "DIMZIN" => style.dimzin.to_string(),
        _ => String::new(),
    }
}

/// Compare's rows: every variable of `first`, or only those `second`
/// differs in, ordered by description.
fn compare_rows(doc: &Document, first: &DimStyle, second: Option<&DimStyle>) -> Vec<CompareRow> {
    let mut rows: Vec<CompareRow> = COMPARE_VARS
        .iter()
        .filter_map(|(key, variable, _)| {
            let a = compare_value(doc, first, variable);
            let b = second.map(|s| compare_value(doc, s, variable));
            if b.as_ref().is_some_and(|b| *b == a) {
                return None;
            }
            Some(CompareRow {
                description: compare_description(key),
                variable,
                first: a,
                second: b,
            })
        })
        .collect();
    rows.sort_by_key(|row| row.description.to_lowercase());
    rows
}

/// "Description = value" for each variable `style` sets differently from
/// `base`, in group-code order (the manager's Description).
fn description_lines(doc: &Document, style: &DimStyle, base: &DimStyle) -> Vec<String> {
    let mut vars: Vec<&(&str, &str, i16)> = COMPARE_VARS.iter().collect();
    vars.sort_by_key(|(_, _, code)| *code);
    vars.into_iter()
        .filter_map(|(key, variable, _)| {
            let value = compare_value(doc, style, variable);
            (value != compare_value(doc, base, variable))
                .then(|| format!("{} = {}", compare_description(key), value))
        })
        .collect()
}

/// A dimension text with its stacked fractions (`\S1/2;`) written flat,
/// as the preview draws plain text.
fn flat_text(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find("\\S") {
        out.push_str(&rest[..at]);
        let tail = &rest[at + 2..];
        let end = tail.find(';').unwrap_or(tail.len());
        out.push_str(&tail[..end].replace(['^', '#'], "/"));
        rest = tail.get(end + 1..).unwrap_or("");
    }
    out.push_str(rest);
    out
}

/// The sample values of the preview, written the way `style` writes them.
/// A family member shows only the dimensions it is for.
fn preview_texts(style: &DimStyle) -> PreviewTexts {
    // The sample part is drawn to the style's text height, so its lengths
    // read larger with a larger text.
    let f = style.dimtxt.abs() / 2.5;
    let at = |x: f64, y: f64| Vector3::new(x * f, y * f, 0.0);
    let text = |dim: Dimension| {
        flat_text(&crate::entities::dimension::dimension_text_value(&dim, Some(style)).unwrap_or_default())
    };
    // The lengths of the preview's own sample parts: the plate's lower edge
    // and side, the falling edge, the circle and the corner.
    let angle = 45f64.to_radians();
    let slant = (18f64 * 18.0 + 14.0 * 14.0).sqrt();
    let mut texts = PreviewTexts {
        horizontal: text(Dimension::Aligned(DimensionAligned::new(at(0.0, 0.0), at(22.0, 0.0)))),
        vertical: text(Dimension::Aligned(DimensionAligned::new(at(0.0, 0.0), at(0.0, 10.0)))),
        aligned: text(Dimension::Aligned(DimensionAligned::new(at(0.0, 0.0), at(slant, 0.0)))),
        radius: text(Dimension::Radius(DimensionRadius::new(at(0.0, 0.0), at(8.0, 0.0)))),
        angle: text(Dimension::Angular3Pt(DimensionAngular3Pt::new(
            at(0.0, 0.0),
            at(10.0, 0.0),
            at(10.0 * angle.cos(), 10.0 * angle.sin()),
        ))),
    };
    let suffix = style.name.rfind('$').map(|at| &style.name[at..]);
    let linear = matches!(suffix, Some("$0"));
    let angular = matches!(suffix, Some("$2"));
    let radial = matches!(suffix, Some("$3" | "$4"));
    if linear || angular || radial {
        if !linear {
            texts.horizontal.clear();
            texts.vertical.clear();
            texts.aligned.clear();
        }
        if !radial {
            texts.radius.clear();
        }
        if !angular {
            texts.angle.clear();
        }
    }
    texts
}

impl OpenCADStudio {
    fn ds_style(&self, name: &str) -> Option<&DimStyle> {
        self.tabs[self.active_tab]
            .scene
            .session.document
            .dim_styles
            .iter()
            .find(|s| s.name.eq_ignore_ascii_case(name))
    }

    fn ds_current(&self) -> String {
        self.tabs[self.active_tab]
            .scene
            .session.document
            .header
            .current_dimstyle_name
            .clone()
    }

    /// The current style's overrides, when they belong to it.
    fn ds_overrides(&self) -> Vec<(i16, document::xdata::XDataValue)> {
        let current = self.ds_current();
        match &self.tabs[self.active_tab].scene.annotation_edits.dim_overrides {
            Some((owner, values)) if owner.eq_ignore_ascii_case(&current) => values.clone(),
            _ => Vec::new(),
        }
    }

    /// The current style with its overrides laid over it.
    fn ds_overridden(&self) -> Option<DimStyle> {
        let mut style = self.ds_style(&self.ds_current())?.clone();
        let doc = &self.tabs[self.active_tab].scene.session.document;
        crate::entities::arrowheads::edit_style(doc, &mut style, |style| {
            dim_override::apply_pairs(style, &self.ds_overrides())
        });
        Some(style)
    }

    /// The current style's extended data with its DIMTALN override.
    fn ds_overridden_extras(&self) -> Option<DimStyleExtras> {
        let style = self.ds_style(&self.ds_current())?;
        let mut extras = dim_style_extras(&self.tabs[self.active_tab].scene.session.document, style.handle);
        if let Some(document::xdata::XDataValue::Integer16(v)) = self
            .ds_overrides()
            .into_iter()
            .find(|(code, _)| *code == dim_override::DIMTALN)
            .map(|(_, v)| v)
        {
            extras.dimtaln = v;
        }
        Some(extras)
    }

    fn ds_set_current(&mut self, name: &str) {
        let i = self.active_tab;
        let doc = &mut self.tabs[i].scene.session.document;
        let Some((style_name, handle)) = doc
            .dim_styles
            .iter()
            .find(|s| s.name.eq_ignore_ascii_case(name))
            .map(|s| (s.name.clone(), s.handle))
        else {
            return;
        };
        doc.header.current_dimstyle_name = style_name;
        doc.header.current_dimstyle_handle = handle;
        crate::scene::creation_style::sync_header_dim_vars(doc);
        // Overrides belong to the style they were made for.
        if self.tabs[i]
            .scene
            .annotation_edits.dim_overrides
            .as_ref()
            .is_some_and(|(owner, _)| !owner.eq_ignore_ascii_case(name))
        {
            self.tabs[i].scene.annotation_edits.dim_overrides = None;
        }
        self.after_style_change(StyleKind::Dim);
    }

    pub(super) fn on_dim_style_dialog_open(&mut self) -> Task<Message> {
        let current = self.ds_current();
        let selected = self
            .ds_style(&current)
            .or_else(|| {
                self.tabs[self.active_tab]
                    .scene
                    .session.document
                    .dim_styles
                    .iter()
                    .next()
            })
            .map(|s| s.name.clone())
            .unwrap_or_else(|| "Standard".to_string());
        self.style_dialogs.dimstyle_selected = selected;
        self.style_dialogs.dsd = Default::default();
        // The current style's overrides, when there are any, are what the
        // window shows first.
        self.style_dialogs.dsd.overrides_selected = !self.ds_overrides().is_empty();
        self.active_modal = Some(ModalKind::DimStyle);
        // Linetypes loaded from Select Linetype belong to the session too.
        self.style_stage_begin_linetypes();
        self.ds_sync_edit();
        Task::none()
    }

    /// The ✕ of the window closes its topmost face first; `false` when only
    /// the manager is open.
    pub(super) fn dim_style_close_face(&mut self) -> bool {
        let d = &mut self.style_dialogs.dsd;
        if d.reload_ask.take().is_some() {
            d.load = None;
            return true;
        }
        if d.notice.take().is_some()
            || d.delete_ask.take().is_some()
            || d.discard_ask.take().is_some()
            || d.load.take().is_some()
            || d.pick.take().is_some()
            || d.create.take().is_some()
            || d.compare.take().is_some()
        {
            d.open_list = None;
            return true;
        }
        false
    }

    /// The window closes: the session's changes become one undo step.
    pub(super) fn dim_style_close(&mut self) {
        self.style_dialogs.dsd = Default::default();
        self.after_style_change(StyleKind::Dim);
        self.style_stage_commit();
        self.style_manager.style_stage = None;
    }

    /// The Text Style manager opened from the settings face closed: what it
    /// did not apply is taken back and the face comes back in the same
    /// transaction.
    pub(super) fn dim_style_back_from_text_styles(&mut self) {
        self.style_stage_child_close();
        self.active_modal = Some(ModalKind::DimStyle);
        self.reset_modal_geometry();
        // A style made or renamed there is offered in the list.
        let i = self.active_tab;
        if let Some(edit) = self.style_dialogs.dsd.edit.as_mut() {
            let doc = &self.tabs[i].scene.session.document;
            if let Some(style) = doc.text_styles.iter().find(|t| t.handle == edit.draft.dimtxsty_handle) {
                edit.draft.dimtxsty = style.name.clone();
            }
        }
    }

    /// The view of the window's current face.
    pub(in crate::app) fn dim_style_view(&self) -> View<'_> {
        let tab = &self.tabs[self.active_tab];
        let doc = &tab.scene.session.document;
        let current = &doc.header.current_dimstyle_name;
        let styles = Self::dim_style_rows(doc);
        let overrides = self.ds_overrides();
        let override_lines: Vec<String> = match self.ds_style(current) {
            Some(base) => {
                let mut over = base.clone();
                dim_override::apply_pairs(&mut over, &overrides);
                description_lines(doc, &over, base)
            }
            None => Vec::new(),
        };
        let d = &self.style_dialogs.dsd;
        let shown = if let Some(edit) = &d.edit {
            Some(edit.draft.clone())
        } else if d.overrides_selected {
            self.ds_overridden()
        } else {
            self.ds_style(&self.style_dialogs.dimstyle_selected).cloned()
        };
        // Another style reads as the current one plus what it changes; a
        // family member reads as its parent.
        let member_of = ui::family_member(&self.style_dialogs.dimstyle_selected).map(|(parent, _)| parent.to_string());
        let other_lines = match (self.ds_style(&self.style_dialogs.dimstyle_selected), self.ds_style(current)) {
            (Some(style), Some(base))
                if !d.overrides_selected && member_of.is_none() && style.handle != base.handle =>
            {
                description_lines(doc, style, base)
            }
            _ => Vec::new(),
        };
        let description = if d.overrides_selected && !override_lines.is_empty() {
            format!("{} + {}", current, override_lines.join(", "))
        } else if !other_lines.is_empty() {
            format!("{} + {}", current, other_lines.join(", "))
        } else {
            member_of.unwrap_or_else(|| self.style_dialogs.dimstyle_selected.clone())
        };
        let arrow = |s: &DimStyle, handle| {
            if s.dimtsz > 0.0 {
                "Oblique".to_string()
            } else {
                crate::entities::arrowheads::label(doc, handle)
            }
        };
        let arrows_of = |s: &DimStyle| PreviewArrows {
            first: arrow(s, if s.dimsah { s.dimblk1 } else { s.dimblk }),
            second: arrow(s, if s.dimsah { s.dimblk2 } else { s.dimblk }),
            leader: crate::entities::arrowheads::label(doc, s.dimldrblk),
        };
        let shown_arrows = shown.as_ref().map(arrows_of).unwrap_or_default();
        let names = match &d.edit {
            Some(edit) => {
                let s = &edit.draft;
                let a = arrows_of(s);
                DraftNames {
                    dimltype: linetype_name(doc, s.dimltex_handle),
                    ext1: linetype_name(doc, s.dimltex1_handle),
                    ext2: linetype_name(doc, s.dimltex2_handle),
                    first: a.first,
                    second: a.second,
                    leader: a.leader,
                    text_style: text_style_name(doc, s),
                }
            }
            None => DraftNames::default(),
        };
        let linetypes = Self::dim_linetype_rows(doc);
        let mut text_styles: Vec<String> = doc
            .text_styles
            .iter()
            .filter(|t| !t.is_shape_file && !t.name.is_empty())
            .map(|t| t.name.clone())
            .collect();
        text_styles.sort_by_key(|n| n.to_lowercase());
        let compare_rows = match &d.compare {
            Some(c) => match self.ds_style(&c.first) {
                Some(first) => {
                    let second = c
                        .second
                        .as_ref()
                        .filter(|s| **s != c.first)
                        .and_then(|s| self.ds_style(s));
                    compare_rows(doc, first, second)
                }
                None => Vec::new(),
            },
            None => Vec::new(),
        };
        View {
            dialog: d,
            styles,
            selected: &self.style_dialogs.dimstyle_selected,
            current,
            overrides: override_lines,
            preview: shown.as_ref().map(preview_texts).unwrap_or_default(),
            shown,
            shown_arrows,
            description,
            loaded_linetypes: doc.line_types.iter().map(|lt| lt.name.clone()).collect(),
            linetypes,
            names,
            arrow_opts: crate::entities::arrowheads::options(std::iter::empty()),
            text_styles,
            user_blocks: super::mleader_style::user_blocks(doc),
            compare_rows,
        }
    }

    /// The linetypes a dimension or extension line can take.
    fn dim_linetype_rows(doc: &document::Document) -> Vec<LinetypeRow> {
        let mut linetypes = vec![
            LinetypeRow {
                name: "ByLayer".into(),
                description: String::new(),
                pattern: Vec::new(),
            },
            LinetypeRow {
                name: "ByBlock".into(),
                description: String::new(),
                pattern: Vec::new(),
            },
        ];
        linetypes.extend(
            doc.line_types
                .iter()
                .filter(|lt| {
                    !lt.name.eq_ignore_ascii_case("ByLayer") && !lt.name.eq_ignore_ascii_case("ByBlock")
                })
                .map(|lt| LinetypeRow {
                    name: lt.name.clone(),
                    description: lt.description.clone(),
                    pattern: lt.elements.iter().map(|e| e.length).collect(),
                }),
        );
        linetypes
    }

    /// The rows of the style list, by name, with which of them are in use.
    fn dim_style_rows(doc: &document::Document) -> Vec<StyleRow> {
        let used: Vec<String> = doc
            .entities()
            .filter_map(|entity| match entity {
                document::EntityType::Dimension(dim) => Some(dim.base().style_name.to_lowercase()),
                document::EntityType::Leader(leader) => Some(leader.dimension_style.to_lowercase()),
                _ => None,
            })
            .collect();
        let mut styles: Vec<StyleRow> = doc
            .dim_styles
            .iter()
            .map(|s| StyleRow {
                name: s.name.clone(),
                annotative: s.annotative,
                xref: is_xref(s),
                in_use: used.contains(&s.name.to_lowercase()),
            })
            .collect();
        styles.sort_by_key(|s| s.name.to_lowercase());
        styles
    }

    fn ds_focus(&self, id: iced::widget::Id) -> Task<Message> {
        Task::batch([
            iced::widget::operation::focus(id.clone()),
            iced::widget::operation::select_all(id),
        ])
    }

    fn ds_begin_edit(&mut self, mode: Mode, name: String, draft: DimStyle, extras: DimStyleExtras) {
        self.style_dialogs.dsd.edit = Some(Edit {
            mode,
            name,
            texts: texts_of(&draft, extras),
            dimtaln: extras.dimtaln,
            draft,
            tab: 0,
            dirty: false,
        });
        self.style_dialogs.dsd.context = None;
        self.style_dialogs.dsd.open_list = None;
    }

    fn ds_name_notice(&self, name: &str) -> Option<Notice> {
        if name.is_empty() {
            Some(Notice::EmptyName)
        } else if unsupported_name(name) {
            Some(Notice::UnsupportedCharacters)
        } else if self.style_exists(StyleKind::Dim, name) {
            Some(Notice::Exists(name.to_string()))
        } else {
            None
        }
    }

    /// The settings under the preview always belong to the selected entry:
    /// a face that no longer matches it is dropped and the selected style's
    /// (or the current style's overrides) opened.
    fn ds_sync_edit(&mut self) {
        let d = &self.style_dialogs.dsd;
        if d.compare.is_some() || d.create.is_some() {
            return;
        }
        let selected_handle = self.ds_style(&self.style_dialogs.dimstyle_selected).map(|s| s.handle);
        let current_selected = self.style_dialogs.dimstyle_selected.eq_ignore_ascii_case(&self.ds_current());
        let keep = match d.edit.as_ref().map(|e| &e.mode) {
            None => false,
            Some(Mode::New(_)) => true,
            Some(Mode::Override) => d.overrides_selected || current_selected,
            Some(Mode::Modify) => {
                !d.overrides_selected
                    && d.edit.as_ref().map(|e| e.draft.handle) == selected_handle
            }
        };
        if keep {
            // A rename keeps the face; its caption follows.
            if let Some(e) = self.style_dialogs.dsd.edit.as_mut().filter(|e| e.mode == Mode::Modify) {
                e.name = ui::display_name(&self.style_dialogs.dimstyle_selected);
            }
            return;
        }
        self.style_dialogs.dsd.edit = None;
        if self.style_dialogs.dsd.overrides_selected {
            if let (Some(style), Some(extras)) = (self.ds_overridden(), self.ds_overridden_extras()) {
                let name = style.name.clone();
                self.ds_begin_edit(Mode::Override, name, style, extras);
            }
        } else if let Some(style) = self.ds_style(&self.style_dialogs.dimstyle_selected).cloned() {
            let extras = dim_style_extras(&self.tabs[self.active_tab].scene.session.document, style.handle);
            let name = ui::display_name(&self.style_dialogs.dimstyle_selected);
            self.ds_begin_edit(Mode::Modify, name, style, extras);
        }
        // The face's tab survives a change of style.
        if let (Some(e), Some(tab)) = (self.style_dialogs.dsd.edit.as_mut(), self.style_dialogs.dsd.last_tab) {
            e.tab = tab;
        }
    }

    /// Leaving the selected entry applies what its settings changed;
    /// `Some` when a value is refused and the selection must stay.
    fn ds_apply_before_leaving(&mut self) -> Option<Task<Message>> {
        let pending = self
            .style_dialogs.dsd
            .edit
            .as_ref()
            .is_some_and(|e| e.dirty || matches!(e.mode, Mode::New(_)));
        if !pending {
            return None;
        }
        let task = self.ds_ok();
        self.style_dialogs.dsd.edit.is_some().then_some(task)
    }

    pub(super) fn on_dim_style_dlg(&mut self, message: DsMsg) -> Task<Message> {
        let changes_value = matches!(
            message,
            DsMsg::Text(..)
                | DsMsg::Set(..)
                | DsMsg::Toggle(..)
                | DsMsg::Color(..)
                | DsMsg::Arrow(..)
                | DsMsg::Linetype(..)
                | DsMsg::Lineweight(..)
                | DsMsg::PickOk
        );
        let task = self.on_dim_style_dlg_inner(message);
        if let Some(e) = self.style_dialogs.dsd.edit.as_mut() {
            e.dirty |= changes_value;
            self.style_dialogs.dsd.last_tab = Some(e.tab);
        }
        self.ds_sync_edit();
        task
    }

    fn on_dim_style_dlg_inner(&mut self, message: DsMsg) -> Task<Message> {
        let i = self.active_tab;
        let Some(message) = self.style_dialogs.dsd.edit(message) else {
            return Task::none();
        };
        match message {
            DsMsg::Select(name) => return self.on_dim_style_select(name),
            DsMsg::SelectOverrides => return self.on_dim_style_select_overrides(),
            DsMsg::Context(name) => return self.on_dim_style_context(name),
            DsMsg::RenameStart(name) => return self.on_dim_style_rename_start(name),
            DsMsg::RenameCommit => return self.on_dim_style_rename_commit(i),
            DsMsg::SetCurrent => return self.on_dim_style_set_current(),
            DsMsg::DiscardAnswer(yes) => return self.on_dim_style_discard_answer(yes, i),
            DsMsg::SaveOverrides => return self.on_dim_style_save_overrides(i),
            DsMsg::New => return self.on_dim_style_new(),
            DsMsg::CreateStart(start) => return self.on_dim_style_create_start(start),
            DsMsg::CreateContinue => return self.ds_create_continue(),
            DsMsg::NoticeClose => return self.on_dim_style_notice_close(),
            DsMsg::Modify => return self.on_dim_style_modify(i),
            DsMsg::Override => return self.on_dim_style_override(),
            DsMsg::Compare => return self.on_dim_style_compare(),
            DsMsg::CompareCopy => return self.on_dim_style_compare_copy(),
            DsMsg::Delete(name) => return self.on_dim_style_delete(name),
            DsMsg::DeleteAnswer(yes) => return self.on_dim_style_delete_answer(yes, i),
            DsMsg::Help => return self.on_dim_style_help(),
            DsMsg::Set(field, code) => return self.on_dim_style_set(field, code, i),
            DsMsg::Color(field, color) => return self.on_dim_style_color(field, color),
            DsMsg::ColorMore(field) => return self.on_dim_style_color_more(field),
            DsMsg::OpenList(field) => return self.on_dim_style_open_list(field),
            DsMsg::Arrow(slot, value) => return self.on_dim_style_arrow(slot, value, i),
            DsMsg::Linetype(field, value) => return self.on_dim_style_linetype(field, value, i),
            DsMsg::Lineweight(field, weight) => return self.on_dim_style_lineweight(field, weight),
            DsMsg::PickOk => return self.on_dim_style_pick_ok(),
            // Load… lists the program's linetypes first; File… picks a
            // `.lin` file instead.
            DsMsg::PickLoad => return self.on_dim_style_pick_load(),
            DsMsg::LoadFile => {
                return Task::perform(crate::io::pick_linetype_file_named(), |picked| {
                    Message::DimStyleDlg(DsMsg::LoadFileChosen(picked))
                });
            }
            DsMsg::LoadFileChosen(Some(file)) => return self.on_dim_style_load_file_chosen(file),
            DsMsg::LoadFileChosen(None) => {}
            // OK asks about the ticked linetypes the drawing already has, one
            // by one, before loading anything.
            DsMsg::LoadOk => return self.on_dim_style_load_ok(i),
            DsMsg::ReloadAnswer(answer) => return self.on_dim_style_reload_answer(answer),
            DsMsg::TextStyles => return self.ds_open_text_styles(),
            DsMsg::Ok => return self.ds_ok(),
            DsMsg::Open => return self.on_dim_style_dialog_open(),
            // `Dialog::edit` applied the rest.
            _ => {}
        }
        Task::none()
    }

    fn on_dim_style_select(&mut self, name: String) -> Task<Message> {
        if let Some(refused) = self.ds_apply_before_leaving() {
            return refused;
        }
        self.style_dialogs.dimstyle_selected = name;
        self.style_dialogs.dsd.overrides_selected = false;
        self.style_dialogs.dsd.context = None;
        self.style_dialogs.dsd.edit = None;
        Task::none()
    }

    fn on_dim_style_select_overrides(&mut self) -> Task<Message> {
        if let Some(refused) = self.ds_apply_before_leaving() {
            return refused;
        }
        self.style_dialogs.dimstyle_selected = self.ds_current();
        self.style_dialogs.dsd.overrides_selected = true;
        self.style_dialogs.dsd.context = None;
        self.style_dialogs.dsd.edit = None;
        Task::none()
    }

    /// Set Current on another style discards the overrides: the answer.
    fn on_dim_style_discard_answer(&mut self, yes: bool, i: usize) -> Task<Message> {
        if let Some(name) = self.style_dialogs.dsd.discard_ask.take() {
            if yes {
                self.tabs[i].scene.annotation_edits.dim_overrides = None;
                self.ds_set_current(&name);
            }
        }
        Task::none()
    }

    fn on_dim_style_notice_close(&mut self) -> Task<Message> {
        self.style_dialogs.dsd.notice = None;
        if self.style_dialogs.dsd.create.is_some() {
            return self.ds_focus(iced::widget::Id::new("ds-new-name"));
        }
        if self.style_dialogs.dsd.rename.is_some() {
            return self.ds_focus(iced::widget::Id::new("ds-rename"));
        }
        Task::none()
    }

    fn on_dim_style_modify(&mut self, i: usize) -> Task<Message> {
        if self.style_dialogs.dsd.overrides_selected {
            return self.on_dim_style_dlg(DsMsg::Override);
        }
        let name = self.style_dialogs.dimstyle_selected.clone();
        if let Some(style) = self.ds_style(&name).cloned() {
            let extras = dim_style_extras(&self.tabs[i].scene.session.document, style.handle);
            self.ds_begin_edit(Mode::Modify, ui::display_name(&name), style, extras);
        }
        Task::none()
    }

    fn on_dim_style_compare(&mut self) -> Task<Message> {
        let first = self.style_dialogs.dimstyle_selected.clone();
        self.style_dialogs.dsd.context = None;
        self.style_dialogs.dsd.compare = Some(CompareState {
            second: Some(first.clone()),
            first,
        });
        Task::none()
    }

    /// A list or radio choice, by its code.
    fn on_dim_style_set(&mut self, field: &'static str, code: String, i: usize) -> Task<Message> {
        self.style_dialogs.dsd.open_list = None;
        let doc = &self.tabs[i].scene.session.document;
        let text_style = (field == "dimtxsty")
            .then(|| doc.text_styles.get(&code).map(|t| (t.name.clone(), t.handle)))
            .flatten();
        if let Some(e) = self.style_dialogs.dsd.edit.as_mut() {
            ds_set(e, field, &code, text_style);
        }
        Task::none()
    }

    fn on_dim_style_open_list(&mut self, field: &'static str) -> Task<Message> {
        self.style_dialogs.dsd.open_list = if self.style_dialogs.dsd.open_list == Some(field) {
            None
        } else {
            Some(field)
        };
        Task::none()
    }

    fn on_dim_style_lineweight(
        &mut self,
        field: &'static str,
        weight: document::types::LineWeight,
    ) -> Task<Message> {
        self.style_dialogs.dsd.open_list = None;
        if let Some(e) = self.style_dialogs.dsd.edit.as_mut() {
            let value = lineweight_value(weight);
            if field == "dimlwe" {
                e.draft.dimlwe = value;
            } else {
                e.draft.dimlwd = value;
            }
        }
        Task::none()
    }

    fn on_dim_style_pick_ok(&mut self) -> Task<Message> {
        match self.style_dialogs.dsd.pick.take() {
            Some(Pick::Linetype(field, name)) if !name.is_empty() => {
                self.ds_set_linetype(field, &name);
            }
            Some(Pick::UserArrow(slot, name)) if !name.is_empty() => {
                self.ds_set_arrow(slot, &name);
            }
            _ => {}
        }
        Task::none()
    }

    fn on_dim_style_pick_load(&mut self) -> Task<Message> {
        let source = crate::io::linetypes::catalog_source();
        self.style_dialogs.dsd.load = Some(LoadDraft {
            file: String::new(),
            dir: None,
            entries: crate::io::linetypes::source_entries(&source),
            source,
            picked: Vec::new(),
        });
        Task::none()
    }

    fn on_dim_style_load_file_chosen(
        &mut self,
        file: crate::io::PickedLinetypeFile,
    ) -> Task<Message> {
        if let Some(load) = self.style_dialogs.dsd.load.as_mut() {
            load.entries = crate::io::linetypes::source_entries(&file.source);
            load.file = file.name;
            load.source = file.source;
            load.dir = file.dir;
            load.picked.clear();
        }
        Task::none()
    }

    fn on_dim_style_load_ok(&mut self, i: usize) -> Task<Message> {
        if let Some(load) = self.style_dialogs.dsd.load.as_ref() {
            match ReloadAsk::for_load(load, &self.tabs[i].scene.session.document) {
                Some(ask) => self.style_dialogs.dsd.reload_ask = Some(ask),
                None => self.ds_finish_load(Vec::new()),
            }
        }
        Task::none()
    }

    /// The answer to the reload question of Load Linetypes.
    fn on_dim_style_reload_answer(
        &mut self,
        answer: crate::ui::style::mleaderstyle::Reload,
    ) -> Task<Message> {
        if let Some(mut ask) = self.style_dialogs.dsd.reload_ask.take() {
            match ask.answer(answer) {
                Some(Ok(reload)) => self.ds_finish_load(reload),
                // Nothing is loaded and Load Linetypes closes.
                Some(Err(())) => self.style_dialogs.dsd.load = None,
                None => self.style_dialogs.dsd.reload_ask = Some(ask),
            }
        }
        Task::none()
    }

    fn on_dim_style_context(&mut self, name: Option<String>) -> Task<Message> {
        if let Some(refused) = self.ds_apply_before_leaving() {
            return refused;
        }
        self.style_dialogs.dsd.context = if self.style_dialogs.dsd.context == name { None } else { name };
        match self.style_dialogs.dsd.context.clone() {
            Some(name) if name == ui::OVERRIDES => {
                self.style_dialogs.dimstyle_selected = self.ds_current();
                self.style_dialogs.dsd.overrides_selected = true;
            }
            Some(name) => {
                self.style_dialogs.dimstyle_selected = name;
                self.style_dialogs.dsd.overrides_selected = false;
            }
            None => {}
        }
        Task::none()
    }

    fn on_dim_style_rename_start(&mut self, name: String) -> Task<Message> {
        self.style_dialogs.dsd.context = None;
        // Renaming the overrides names a new style made of them.
        if name == ui::OVERRIDES {
            if !self.ds_overrides().is_empty() {
                self.style_dialogs.dimstyle_selected = self.ds_current();
                self.style_dialogs.dsd.overrides_selected = true;
                self.style_dialogs.dsd.rename = Some((name, tr!("dim-style", "style-overrides")));
                return self.ds_focus(iced::widget::Id::new("ds-rename"));
            }
        } else if self
            .ds_style(&name)
            .is_some_and(|s| !is_xref(s) && ui::family_member(&s.name).is_none())
        {
            self.style_dialogs.dimstyle_selected = name.clone();
            self.style_dialogs.dsd.rename = Some((name.clone(), name));
            return self.ds_focus(iced::widget::Id::new("ds-rename"));
        }
        Task::none()
    }

    fn on_dim_style_rename_commit(&mut self, i: usize) -> Task<Message> {
        if let Some((old, new)) = self.style_dialogs.dsd.rename.clone() {
            let new = new.trim().to_string();
            if old == ui::OVERRIDES {
                if new == tr!("dim-style", "style-overrides") {
                    self.style_dialogs.dsd.rename = None;
                } else if let Some(notice) = self.ds_name_notice(&new) {
                    self.style_dialogs.dsd.notice = Some(notice);
                } else if let (Some(mut style), Some(extras)) =
                    (self.ds_overridden(), self.ds_overridden_extras())
                {
                    let doc = &mut self.tabs[i].scene.session.document;
                    style.name = new.clone();
                    style.handle = doc.allocate_handle();
                    style.xref_dependent = false;
                    let handle = style.handle;
                    let _ = doc.dim_styles.add(style);
                    set_dim_style_extras(doc, handle, extras);
                    self.tabs[i].scene.annotation_edits.dim_overrides = None;
                    self.style_dialogs.dimstyle_selected = new;
                    self.style_dialogs.dsd.overrides_selected = false;
                    self.style_dialogs.dsd.rename = None;
                    self.after_style_change(StyleKind::Dim);
                }
                return Task::none();
            }
            // Style names are not case sensitive: a change of case
            // keeps the name.
            if new.eq_ignore_ascii_case(&old) {
                self.style_dialogs.dsd.rename = None;
            } else if let Some(notice) = self.ds_name_notice(&new) {
                self.style_dialogs.dsd.notice = Some(notice);
            } else {
                self.rename_style_storage(StyleKind::Dim, &old, &new);
                if self.tabs[i]
                    .scene
                    .annotation_edits.dim_overrides
                    .as_ref()
                    .is_some_and(|(owner, _)| owner.eq_ignore_ascii_case(&old))
                {
                    if let Some((owner, _)) = self.tabs[i].scene.annotation_edits.dim_overrides.as_mut() {
                        *owner = new.clone();
                    }
                }
                self.style_dialogs.dimstyle_selected = new;
                self.style_dialogs.dsd.rename = None;
                self.after_style_change(StyleKind::Dim);
            }
        }
        Task::none()
    }

    fn on_dim_style_set_current(&mut self) -> Task<Message> {
        self.style_dialogs.dsd.context = None;
        let name = self.style_dialogs.dimstyle_selected.clone();
        // The overrides and a family member are never made current.
        if self.style_dialogs.dsd.overrides_selected || ui::family_member(&name).is_some() {
            return Task::none();
        }
        if !name.eq_ignore_ascii_case(&self.ds_current()) && !self.ds_overrides().is_empty() {
            self.style_dialogs.dsd.discard_ask = Some(name);
        } else {
            self.ds_set_current(&name);
        }
        Task::none()
    }

    /// The overrides entry's actions: Save to current style.
    fn on_dim_style_save_overrides(&mut self, i: usize) -> Task<Message> {
        self.style_dialogs.dsd.context = None;
        if let (Some(style), Some(extras)) = (self.ds_overridden(), self.ds_overridden_extras()) {
            let doc = &mut self.tabs[i].scene.session.document;
            let (handle, name) = (style.handle, style.name.clone());
            doc.dim_styles.add_or_replace(style);
            set_dim_style_extras(doc, handle, extras);
            self.tabs[i].scene.annotation_edits.dim_overrides = None;
            self.ds_refresh_dimensions(&name);
            self.style_dialogs.dimstyle_selected = name;
            self.style_dialogs.dsd.overrides_selected = false;
            self.after_style_change(StyleKind::Dim);
        }
        Task::none()
    }

    fn on_dim_style_new(&mut self) -> Task<Message> {
        if let Some(refused) = self.ds_apply_before_leaving() {
            return refused;
        }
        let start = if self.style_dialogs.dsd.overrides_selected {
            self.ds_current()
        } else {
            self.style_dialogs.dimstyle_selected.clone()
        };
        let annotative = self.ds_style(&start).is_some_and(|s| s.annotative);
        self.style_dialogs.dsd.context = None;
        self.style_dialogs.dsd.create = Some(CreateDraft {
            name: crate::i18n::plain(tr!("dim-style", "copy-of", name = start.clone())),
            start_with: start,
            annotative,
            use_for: 0,
        });
        self.ds_focus(iced::widget::Id::new("ds-new-name"))
    }

    fn on_dim_style_create_start(&mut self, start: String) -> Task<Message> {
        let annotative = self.ds_style(&start).is_some_and(|s| s.annotative);
        if let Some(draft) = self.style_dialogs.dsd.create.as_mut() {
            // A name still as offered follows the style it copies.
            let offered = crate::i18n::plain(tr!("dim-style", "copy-of", name = draft.start_with.clone()));
            if draft.name == offered {
                draft.name = crate::i18n::plain(tr!("dim-style", "copy-of", name = start.clone()));
            }
            draft.start_with = start;
            draft.annotative = annotative;
        }
        Task::none()
    }

    fn on_dim_style_override(&mut self) -> Task<Message> {
        if let Some(refused) = self.ds_apply_before_leaving() {
            return refused;
        }
        // Override… changes the current style only.
        if !self.style_dialogs.dsd.overrides_selected
            && !self.style_dialogs.dimstyle_selected.eq_ignore_ascii_case(&self.ds_current())
        {
            return Task::none();
        }
        if let (Some(style), Some(extras)) = (self.ds_overridden(), self.ds_overridden_extras()) {
            let name = style.name.clone();
            self.ds_begin_edit(Mode::Override, name, style, extras);
        }
        Task::none()
    }

    fn on_dim_style_compare_copy(&mut self) -> Task<Message> {
        let view = self.dim_style_view();
        let mut out = String::new();
        for row in &view.compare_rows {
            out.push_str(&row.description);
            out.push('\t');
            out.push_str(row.variable);
            out.push('\t');
            out.push_str(&row.first);
            if let Some(second) = &row.second {
                out.push('\t');
                out.push_str(second);
            }
            out.push_str("\r\n");
        }
        crate::sys::clipboard_write(out)
    }

    fn on_dim_style_delete(&mut self, name: String) -> Task<Message> {
        self.style_dialogs.dsd.context = None;
        if name == ui::OVERRIDES {
            if !self.ds_overrides().is_empty() {
                self.style_dialogs.dsd.delete_ask = Some(name);
            }
            return Task::none();
        }
        let Some(style) = self.ds_style(&name) else {
            return Task::none();
        };
        if is_xref(style) {
            return Task::none();
        }
        // Current and used styles are refused with one notice.
        if name.eq_ignore_ascii_case(&self.ds_current())
            || self.style_in_use(StyleKind::Dim, &name)
        {
            self.style_dialogs.dsd.notice = Some(Notice::Delete(ui::display_name(&name)));
        } else {
            self.style_dialogs.dsd.delete_ask = Some(name);
        }
        Task::none()
    }

    fn on_dim_style_delete_answer(&mut self, yes: bool, i: usize) -> Task<Message> {
        if let Some(name) = self.style_dialogs.dsd.delete_ask.take() {
            if yes && name == ui::OVERRIDES {
                self.tabs[i].scene.annotation_edits.dim_overrides = None;
                self.style_dialogs.dsd.overrides_selected = false;
                self.style_dialogs.dimstyle_selected = self.ds_current();
            } else if yes && self.remove_style_storage(StyleKind::Dim, &name) {
                self.style_dialogs.dimstyle_selected = self.ds_current();
                self.after_style_change(StyleKind::Dim);
            }
        }
        Task::none()
    }

    fn on_dim_style_help(&mut self) -> Task<Message> {
        let help = if self.style_dialogs.dsd.edit.is_some() {
            tr!("dim-style", "help-modify")
        } else if self.style_dialogs.dsd.create.is_some() {
            tr!("dim-style", "help-create")
        } else if self.style_dialogs.dsd.compare.is_some() {
            tr!("dim-style", "help-compare")
        } else {
            tr!("dim-style", "help-manager")
        };
        self.command_line.push_info(&help);
        Task::none()
    }

    fn on_dim_style_color(
        &mut self,
        field: &'static str,
        color: document::types::Color,
    ) -> Task<Message> {
        self.style_dialogs.dsd.open_list = None;
        if let Some(e) = self.style_dialogs.dsd.edit.as_mut() {
            let (index, true_color) = match color {
                AcadColor::ByBlock => (0, None),
                AcadColor::ByLayer => (256, None),
                AcadColor::Index(i) => (i16::from(i), None),
                AcadColor::Rgb { r, g, b } => (
                    crate::ui::color_select::color_to_aci_string(color)
                        .parse()
                        .unwrap_or(7),
                    Some(AcadColor::Rgb { r, g, b }),
                ),
                AcadColor::None => (0, None),
            };
            let d = &mut e.draft;
            match field {
                "dimclrd" => (d.dimclrd, d.dimclrd_true_color) = (index, true_color),
                "dimclre" => (d.dimclre, d.dimclre_true_color) = (index, true_color),
                "dimclrt" => (d.dimclrt, d.dimclrt_true_color) = (index, true_color),
                _ => {
                    d.dimtfill = 2;
                    (d.dimtfillclr, d.dimtfillclr_true_color) = (index, true_color);
                }
            }
        }
        Task::none()
    }

    fn on_dim_style_color_more(&mut self, field: &'static str) -> Task<Message> {
        self.style_dialogs.dsd.open_list = None;
        let current = self
            .style_dialogs.dsd
            .edit
            .as_ref()
            .map(|e| {
                let d = &e.draft;
                match field {
                    "dimclrd" => ui::style_color(d.dimclrd, d.dimclrd_true_color),
                    "dimclre" => ui::style_color(d.dimclre, d.dimclre_true_color),
                    "dimclrt" => ui::style_color(d.dimclrt, d.dimclrt_true_color),
                    _ => ui::style_color(d.dimtfillclr, d.dimtfillclr_true_color),
                }
            })
            .unwrap_or(AcadColor::ByBlock);
        self.update(Message::ColorWindow(ColorWindowMsg::OpenColorWindow(
            crate::app::ColorPickTarget::DimStyle(field),
            current,
        )))
    }

    /// Arrowhead 0 first, 1 second, 2 leader; [`OTHER`] opens User Arrow.
    fn on_dim_style_arrow(&mut self, slot: u8, value: String, i: usize) -> Task<Message> {
        self.style_dialogs.dsd.open_list = None;
        if value == OTHER {
            let current = self
                .style_dialogs.dsd
                .edit
                .as_ref()
                .map(|e| {
                    let d = &e.draft;
                    let handle = match slot {
                        0 if d.dimsah => d.dimblk1,
                        0 => d.dimblk,
                        1 if d.dimsah => d.dimblk2,
                        1 => d.dimblk,
                        _ => d.dimldrblk,
                    };
                    crate::entities::arrowheads::label(&self.tabs[i].scene.session.document, handle)
                })
                .unwrap_or_default();
            self.style_dialogs.dsd.pick = Some(Pick::UserArrow(slot, current));
        } else {
            self.ds_set_arrow(slot, &value);
        }
        Task::none()
    }

    /// A linetype field; [`OTHER`] opens Select Linetype.
    fn on_dim_style_linetype(
        &mut self,
        field: &'static str,
        value: String,
        i: usize,
    ) -> Task<Message> {
        self.style_dialogs.dsd.open_list = None;
        if value == OTHER {
            let current = self
                .style_dialogs.dsd
                .edit
                .as_ref()
                .map(|e| {
                    let handle = match field {
                        "dimltex1" => e.draft.dimltex1_handle,
                        "dimltex2" => e.draft.dimltex2_handle,
                        _ => e.draft.dimltex_handle,
                    };
                    linetype_name(&self.tabs[i].scene.session.document, handle)
                })
                .unwrap_or_default();
            self.style_dialogs.dsd.pick = Some(Pick::Linetype(field, current));
        } else {
            self.ds_set_linetype(field, &value);
        }
        Task::none()
    }

    /// Load Linetypes ends: the ticked linetypes the drawing lacks are
    /// added, `reload` are read again; Select Linetype keeps its choice.
    fn ds_finish_load(&mut self, reload: Vec<String>) {
        let Some(load) = self.style_dialogs.dsd.load.take() else {
            return;
        };
        let doc = &mut self.tabs[self.active_tab].scene.session.document;
        crate::io::linetypes::populate_document_named(
            doc,
            &load.source,
            load.dir.as_deref(),
            &load.picked,
        );
        crate::io::linetypes::reload_document_named(doc, &load.source, load.dir.as_deref(), &reload);
    }

    fn ds_set_arrow(&mut self, slot: u8, value: &str) {
        let i = self.active_tab;
        let doc = &mut self.tabs[i].scene.session.document;
        // A standard arrowhead's block is made on first use.
        let Some(handle) = crate::entities::arrowheads::resolve(doc, value) else {
            return;
        };
        let Some(e) = self.style_dialogs.dsd.edit.as_mut() else {
            return;
        };
        crate::entities::arrowheads::edit_style(doc, &mut e.draft, |d| {
            // A tick size overrides the arrow blocks. (#3679)
            if slot < 2 {
                d.dimtsz = 0.0;
            }
            match slot {
                // The first arrowhead sets the second too while they match; a
                // second that differs stays.
                0 if d.dimsah => {
                    d.dimblk1 = handle;
                    if handle == d.dimblk2 {
                        d.dimblk = handle;
                        d.dimsah = false;
                    }
                }
                0 => {
                    d.dimblk = handle;
                    d.dimblk1 = handle;
                    d.dimblk2 = handle;
                }
                1 => {
                    let first = if d.dimsah { d.dimblk1 } else { d.dimblk };
                    if handle == first {
                        d.dimblk = first;
                        d.dimblk1 = first;
                        d.dimblk2 = first;
                        d.dimsah = false;
                    } else {
                        d.dimblk1 = first;
                        d.dimblk2 = handle;
                        d.dimsah = true;
                    }
                }
                _ => d.dimldrblk = handle,
            }
        });
    }

    fn ds_set_linetype(&mut self, field: &str, value: &str) {
        let handle = linetype_handle(&self.tabs[self.active_tab].scene.session.document, value);
        if let Some(e) = self.style_dialogs.dsd.edit.as_mut() {
            match field {
                "dimltex1" => e.draft.dimltex1_handle = handle,
                "dimltex2" => e.draft.dimltex2_handle = handle,
                _ => e.draft.dimltex_handle = handle,
            }
        }
    }

    fn ds_create_continue(&mut self) -> Task<Message> {
        let Some(draft) = self.style_dialogs.dsd.create.clone() else {
            return Task::none();
        };
        let name = if draft.use_for == 0 {
            draft.name.clone()
        } else {
            format!("{}{}", draft.start_with, family_suffix(draft.use_for))
        };
        if draft.use_for == 0 {
            if let Some(notice) = self.ds_name_notice(&name) {
                self.style_dialogs.dsd.notice = Some(notice);
                return Task::none();
            }
        }
        let i = self.active_tab;
        // A family member that exists already is edited in place.
        if let Some(existing) = self.ds_style(&name).cloned() {
            self.style_dialogs.dsd.create = None;
            let extras = dim_style_extras(&self.tabs[i].scene.session.document, existing.handle);
            let title = format!("{}: {}", draft.start_with, ui::use_for_label(draft.use_for));
            self.ds_begin_edit(Mode::Modify, title, existing, extras);
            return Task::none();
        }
        let Some(mut style) = self.ds_style(&draft.start_with).cloned() else {
            return Task::none();
        };
        let extras = dim_style_extras(&self.tabs[i].scene.session.document, style.handle);
        style.name = name.clone();
        style.handle = Handle::NULL;
        style.xref_dependent = false;
        style.annotative = draft.annotative;
        let title = if draft.use_for == 0 {
            name
        } else {
            format!("{}: {}", draft.start_with, ui::use_for_label(draft.use_for))
        };
        let previous = self.style_dialogs.dimstyle_selected.clone();
        self.style_dialogs.dsd.create = None;
        self.ds_begin_edit(Mode::New(previous), title, style, extras);
        Task::none()
    }

    fn ds_ok(&mut self) -> Task<Message> {
        let Some(e) = self.style_dialogs.dsd.edit.as_ref() else {
            return Task::none();
        };
        // A value OK cannot take keeps the face open on its field, selected.
        if let Err(field) = ds_validate(e) {
            if let Some(e) = self.style_dialogs.dsd.edit.as_mut() {
                e.tab = field_tab(field);
            }
            self.style_dialogs.dsd.open_list = None;
            return self.ds_focus(field_id(field));
        }
        let Some(e) = self.style_dialogs.dsd.edit.take() else {
            return Task::none();
        };
        self.style_dialogs.dsd.pick = None;
        self.style_dialogs.dsd.open_list = None;
        let (style, extras) = ds_commit_draft(&e);
        let i = self.active_tab;
        match e.mode {
            Mode::Modify => {
                let doc = &mut self.tabs[i].scene.session.document;
                let handle = style.handle;
                let name = style.name.clone();
                let old = doc.dim_styles.iter().find(|s| s.handle == handle).cloned();
                let old_extras = dim_style_extras(doc, handle);
                // What a parent changes, its family members change too.
                let mut family = Vec::new();
                if let (Some(old), None) = (old, ui::family_member(&name)) {
                    let pairs = dim_override::diff_pairs(&old, &style);
                    let members: Vec<DimStyle> = doc
                        .dim_styles
                        .iter()
                        .filter(|c| {
                            ui::family_member(&c.name).is_some_and(|(p, _)| p.eq_ignore_ascii_case(&name))
                        })
                        .cloned()
                        .collect();
                    for mut member in members {
                        crate::entities::arrowheads::edit_style(doc, &mut member, |member| {
                            dim_override::apply_pairs(member, &pairs)
                        });
                        let mut member_extras = dim_style_extras(doc, member.handle);
                        if extras.jog_height != old_extras.jog_height {
                            member_extras.jog_height = extras.jog_height;
                        }
                        if extras.break_size != old_extras.break_size {
                            member_extras.break_size = extras.break_size;
                        }
                        if extras.dimtaln != old_extras.dimtaln {
                            member_extras.dimtaln = extras.dimtaln;
                        }
                        family.push(member.name.clone());
                        let member_handle = member.handle;
                        doc.dim_styles.add_or_replace(member);
                        set_dim_style_extras(doc, member_handle, member_extras);
                    }
                }
                doc.dim_styles.add_or_replace(style);
                set_dim_style_extras(doc, handle, extras);
                // The header holds the current style: a change to it (its
                // baseline spacing included) is the drawing's from now on.
                if name.eq_ignore_ascii_case(&doc.header.current_dimstyle_name) {
                    crate::scene::creation_style::sync_header_dim_vars(doc);
                }
                self.ds_refresh_dimensions(&name);
                for member in family {
                    self.ds_refresh_dimensions(&member);
                }
            }
            Mode::New(_) => {
                let doc = &mut self.tabs[i].scene.session.document;
                let mut style = style;
                style.handle = doc.allocate_handle();
                let handle = style.handle;
                let name = style.name.clone();
                let _ = doc.dim_styles.add(style);
                set_dim_style_extras(doc, handle, extras);
                self.style_dialogs.dimstyle_selected = name;
                self.style_dialogs.dsd.overrides_selected = false;
            }
            Mode::Override => {
                let current = self.ds_current();
                if let Some(base) = self.ds_style(&current).cloned() {
                    // An overridden baseline spacing is the drawing's DIMDLI.
                    self.tabs[i].scene.session.document.header.dim_line_increment = style.dimdli;
                    let mut pairs = crate::entities::dim_override::diff_pairs(&base, &style);
                    let base_extras = dim_style_extras(&self.tabs[i].scene.session.document, base.handle);
                    if extras.dimtaln != base_extras.dimtaln {
                        pairs.push((
                            crate::entities::dim_override::DIMTALN,
                            document::xdata::XDataValue::Integer16(extras.dimtaln),
                        ));
                    }
                    self.tabs[i].scene.annotation_edits.dim_overrides =
                        (!pairs.is_empty()).then_some((current.clone(), pairs));
                    self.style_dialogs.dimstyle_selected = current;
                    self.style_dialogs.dsd.overrides_selected = self.tabs[i].scene.annotation_edits.dim_overrides.is_some();
                }
            }
        }
        self.after_style_change(StyleKind::Dim);
        Task::none()
    }

    /// Every dimension on `name` is drawn again from its changed style.
    fn ds_refresh_dimensions(&mut self, name: &str) {
        let i = self.active_tab;
        let stale: Vec<Handle> = self.tabs[i]
            .scene
            .session.document
            .entities()
            .filter_map(|entity| match entity {
                document::EntityType::Dimension(dim)
                    if dim.base().style_name.eq_ignore_ascii_case(name) =>
                {
                    Some(entity.common().handle)
                }
                _ => None,
            })
            .collect();
        for &handle in &stale {
            if let Some(document::EntityType::Dimension(dimension)) =
                self.tabs[i].scene.session.document.get_entity_mut(handle)
            {
                crate::entities::dimension::reset_automatic_text_position(dimension.base_mut());
            }
            self.tabs[i].scene.invalidate_dim_block_recorded(handle);
            // An annotative dimension is drawn from the picture of its scale's
            // context: drop those too, or every scale keeps the old style.
            let doc = &mut self.tabs[i].scene.session.document;
            let contexts: Vec<Handle> = doc
                .get_entity(handle)
                .map(|entity| crate::scene::annotative::annotation_context_objects_for_entity(doc, entity))
                .unwrap_or_default()
                .into_iter()
                .map(|(context, _)| context)
                .collect();
            for context in contexts {
                if let Some(document::objects::ObjectType::ObjectContextData(leaf)) = doc.objects.get_mut(&context) {
                    if let document::objects::ObjectContextKind::Dim(dim) = &mut leaf.kind {
                        dim.block = Handle::NULL;
                    }
                }
            }
        }
        // Drawn again now, not at the next regeneration.
        let changes: Vec<(Handle, crate::scene::ChangeKind)> = stale
            .into_iter()
            .map(|handle| (handle, crate::scene::ChangeKind::Modified))
            .collect();
        self.tabs[i].scene.bump_entities(&changes);
    }

    /// Text style "…": the Text Style manager opens as a child of this
    /// window's transaction, so the whole session stays one undo step.
    fn ds_open_text_styles(&mut self) -> Task<Message> {
        if self.style_dialogs.dsd.edit.is_none() {
            return Task::none();
        }
        self.style_dialogs.dsd.open_list = None;
        let parent = self.style_manager.style_stage.take();
        let task = self.on_text_style_dialog_open();
        self.style_manager.style_parent_stage = parent;
        task
    }
}


fn ds_set(e: &mut Edit, field: &str, code: &str, text_style: Option<(String, Handle)>) {
    let value: i16 = code.parse().unwrap_or(0);
    let typed = |key: &str| e.number(key);
    let center_size = typed("dimcen").map(f64::abs).unwrap_or(2.5);
    let tp = typed("dimtp").unwrap_or(0.0);
    let overall = typed("dimscale").filter(|v| *v > 0.0).unwrap_or(1.0);
    let d = &mut e.draft;
    match field {
        "dimtxsty" => {
            if let Some((name, handle)) = text_style {
                d.dimtxsty = name;
                d.dimtxsty_handle = handle;
            }
        }
        "center" => {
            d.dimcen = match value {
                1 => center_size,
                2 => -center_size,
                _ => 0.0,
            }
        }
        "dimarcsym" => d.dimarcsym = value,
        "dimtad" => d.dimtad = value,
        "dimjust" => d.dimjust = value,
        "dimtxtdirection" => d.dimtxtdirection = value == 1,
        "text_align" => {
            (d.dimtih, d.dimtoh) = match value {
                0 => (true, true),
                1 => (false, false),
                _ => (false, true),
            }
        }
        "fit" => {
            d.dimtix = value == 4;
            match value {
                0 => d.dimatfit = 3,
                1 => d.dimatfit = 1,
                2 => d.dimatfit = 2,
                3 => d.dimatfit = 0,
                _ => {}
            }
        }
        "dimtmove" => d.dimtmove = value,
        "scale_mode" => {
            d.dimscale = if value == 1 { 0.0 } else { overall };
        }
        "dimlunit" => {
            d.dimlunit = value;
            d.dimdec = d.dimdec.clamp(0, 8);
        }
        "dimdec" => d.dimdec = value,
        "dimfrac" => d.dimfrac = value,
        "dimdsep" => d.dimdsep = value,
        "dimaunit" => d.dimaunit = value,
        "dimadec" => d.dimadec = value,
        "dimaltu" => d.dimaltu = value,
        "dimaltd" => d.dimaltd = value,
        "dimalttd" => d.dimalttd = value,
        "alt_place" => {
            let template = d.dimpost.replace("\\X", "");
            d.dimpost = if value == 1 {
                format!("\\X{template}")
            } else {
                template
            };
        }
        "tol_method" => {
            let gap = d.dimgap.abs();
            match value {
                1 => {
                    d.dimtol = true;
                    d.dimlim = false;
                    d.dimtm = tp;
                    d.dimgap = gap;
                }
                2 => {
                    d.dimtol = true;
                    d.dimlim = false;
                    d.dimgap = gap;
                    // A deviation needs two values to tell it apart.
                    if (d.dimtp - d.dimtm).abs() < 1e-12 {
                        d.dimtm = -0.0;
                        d.dimtp = tp;
                    }
                }
                3 => {
                    d.dimtol = false;
                    d.dimlim = true;
                    d.dimgap = gap;
                }
                4 => {
                    d.dimtol = false;
                    d.dimlim = false;
                    d.dimgap = -gap.max(f64::EPSILON);
                }
                _ => {
                    d.dimtol = false;
                    d.dimlim = false;
                    d.dimgap = gap;
                }
            }
            if value == 1 {
                let tp_text = e.text("dimtp").to_string();
                e.set_text("dimtm", tp_text);
            }
        }
        "dimtdec" => d.dimtdec = value,
        "dimtolj" => d.dimtolj = value,
        "dimtaln" => {
            e.dimtaln = value;
        }
        // The list's two entries without a color; a color comes through
        // `on_dim_style_color`.
        "fill" => d.dimtfill = i16::from(code == "background"),
        _ => {}
    }
}


/// The typed values of the face: the first field OK cannot take. A field
/// the face shows inert is not checked; extension and baseline distances
/// typed negative are not refused but left as they were (see
/// `ds_commit_draft`).
fn ds_validate(e: &Edit) -> Result<(), &'static str> {
    let num = |field: &'static str| -> Result<f64, &'static str> { e.number(field).ok_or(field) };
    let non_negative = |field: &'static str| -> Result<f64, &'static str> {
        num(field).and_then(|v| if v < 0.0 { Err(field) } else { Ok(v) })
    };
    let positive = |field: &'static str| -> Result<f64, &'static str> {
        num(field).and_then(|v| if v <= 0.0 { Err(field) } else { Ok(v) })
    };
    let d = &e.draft;
    for field in ["dimdli", "dimexe", "dimexo"] {
        num(field)?;
    }
    for field in ["dimasz", "dimbreak", "dimgap", "dimrnd"] {
        non_negative(field)?;
    }
    positive("dimtxt")?;
    if draws_ticks_hint(d) {
        non_negative("dimdle")?;
    }
    if d.dimfxlon {
        non_negative("dimfxl")?;
    }
    if center_mode(d.dimcen) != 0 {
        non_negative("dimcen")?;
    }
    let jog = num("dimjogang")?;
    if !(5.0..=90.0).contains(&jog) {
        return Err("dimjogang");
    }
    positive("dimjag")?;
    if ui::linear_kind_is_fraction(d.dimlunit) || ui::tolerance_method(d) != 0 {
        positive("dimtfac")?;
    }
    if !d.annotative && d.dimscale != 0.0 {
        non_negative("dimscale")?;
    }
    positive("dimlfac")?;
    if ui::zero_flag(d.dimzin, 0) {
        positive("dimmzf")?;
    }
    if d.dimalt {
        positive("dimaltf")?;
        non_negative("dimaltrnd")?;
        if ui::zero_flag(d.dimaltz, 0) {
            positive("dimaltmzf")?;
        }
    }
    if matches!(ui::tolerance_method(d), 1..=3) {
        num("dimtp")?;
        num("dimtm")?;
    }
    Ok(())
}

fn draws_ticks_hint(d: &DimStyle) -> bool {
    d.dimtsz > 0.0
}

/// The style and extras OK writes: the draft with the typed values.
fn ds_commit_draft(e: &Edit) -> (DimStyle, DimStyleExtras) {
    let mut d = e.draft.clone();
    let typed = |field: &str, fallback: f64| -> f64 { e.number(field).unwrap_or(fallback) };
    d.dimdle = typed("dimdle", d.dimdle);
    // A negative distance here is not refused; the value stays as it was.
    let kept = |field: &str, old: f64| Some(typed(field, old)).filter(|v| *v >= 0.0).unwrap_or(old);
    d.dimdli = kept("dimdli", d.dimdli);
    d.dimexe = kept("dimexe", d.dimexe);
    d.dimexo = kept("dimexo", d.dimexo);
    d.dimfxl = typed("dimfxl", d.dimfxl);
    d.dimasz = typed("dimasz", d.dimasz);
    d.dimcen = match center_mode(d.dimcen) {
        1 => typed("dimcen", d.dimcen).abs(),
        2 => -typed("dimcen", d.dimcen).abs(),
        _ => 0.0,
    };
    d.dimjogang = typed("dimjogang", d.dimjogang.to_degrees()).to_radians();
    d.dimtxt = typed("dimtxt", d.dimtxt);
    d.dimtfac = typed("dimtfac", d.dimtfac);
    let gap = typed("dimgap", d.dimgap.abs()).abs();
    d.dimgap = if d.dimgap < 0.0 { -gap.max(f64::EPSILON) } else { gap };
    if d.annotative {
        d.dimscale = 0.0;
    } else if d.dimscale != 0.0 {
        d.dimscale = typed("dimscale", d.dimscale);
    }
    d.dimrnd = typed("dimrnd", d.dimrnd);
    // A template whose prefix and suffix were not changed stays as written
    // ("<>" and "" both read as neither).
    let below = alt_below(&d);
    let typed_post = (e.text("prefix").to_string(), e.text("suffix").to_string());
    if split_template(&d.dimpost.replace("\\X", ""), "<>") != typed_post {
        let template = join_template(&typed_post.0, &typed_post.1, "<>");
        d.dimpost = if below {
            format!("\\X{template}")
        } else {
            template
        };
    }
    let lfac = typed("dimlfac", d.dimlfac.abs()).abs();
    d.dimlfac = if d.dimlfac < 0.0 { -lfac } else { lfac };
    d.dimmzf = typed("dimmzf", d.dimmzf);
    d.dimmzs = e.text("dimmzs").to_string();
    d.dimaltf = typed("dimaltf", d.dimaltf);
    d.dimaltrnd = typed("dimaltrnd", d.dimaltrnd);
    let typed_alt = (e.text("alt_prefix").to_string(), e.text("alt_suffix").to_string());
    if split_template(&d.dimapost, "[]") != typed_alt {
        d.dimapost = join_template(&typed_alt.0, &typed_alt.1, "[]");
    }
    d.dimaltmzf = typed("dimaltmzf", d.dimaltmzf);
    d.dimaltmzs = e.text("dimaltmzs").to_string();
    d.dimtp = typed("dimtp", d.dimtp);
    d.dimtm = if ui::tolerance_method(&e.draft) == 1 {
        d.dimtp
    } else {
        typed("dimtm", d.dimtm)
    };
    let extras = DimStyleExtras {
        jog_height: typed("dimjag", 1.5),
        break_size: typed("dimbreak", 3.75),
        dimtaln: e.dimtaln,
    };
    (d, extras)
}

#[cfg(test)]
mod typed_unit_tests {
    use crate::app::{Message, OpenCADStudio};
    use crate::ui::style::dimstyle::DsMsg;

    /// A millimetre drawing that shows grads, with the Modify face of its
    /// current dimension style open.
    fn modify_face() -> (OpenCADStudio, String) {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let header = &mut app.tabs[i].scene.session.document.header;
        header.insertion_units = 4;
        header.angular_unit_format = 2;
        let name = header.current_dimstyle_name.clone();
        let _ = app.update(Message::DimStyleDlg(DsMsg::Open));
        let _ = app.update(Message::DimStyleDlg(DsMsg::Select(name.clone())));
        let _ = app.update(Message::DimStyleDlg(DsMsg::Modify));
        assert!(
            app.style_dialogs.dsd.edit.is_some(),
            "the Modify face opens"
        );
        (app, name)
    }

    fn typed(app: &mut OpenCADStudio, field: &'static str, value: &str) {
        let _ = app.update(Message::DimStyleDlg(DsMsg::Text(field, value.into())));
    }

    fn style(app: &OpenCADStudio, name: &str) -> document::tables::DimStyle {
        app.tabs[app.active_tab]
            .scene
            .session
            .document
            .dim_styles
            .iter()
            .find(|style| style.name.eq_ignore_ascii_case(name))
            .cloned()
            .expect("the style")
    }

    #[test]
    fn a_box_reads_its_value_as_a_size_a_factor_or_degrees() {
        let (mut app, name) = modify_face();
        typed(&mut app, "dimasz", "2cm");
        typed(&mut app, "dimtxt", "=5/2");
        typed(&mut app, "dimscale", "=3/2");
        // The jog angle box is in degrees: a plain number stays degrees, a
        // unit name converts.
        typed(&mut app, "dimjogang", "50g");
        let _ = app.update(Message::DimStyleDlg(DsMsg::Ok));
        let ds = style(&app, &name);
        assert!((ds.dimasz - 20.0).abs() < 1e-9, "{}", ds.dimasz);
        assert!((ds.dimtxt - 2.5).abs() < 1e-9, "{}", ds.dimtxt);
        assert!((ds.dimscale - 1.5).abs() < 1e-9, "{}", ds.dimscale);
        assert!((ds.dimjogang.to_degrees() - 45.0).abs() < 1e-9);
    }

    #[test]
    fn another_arrowhead_lets_go_of_the_earlier_block() {
        let (mut app, name) = modify_face();
        app.ds_set_arrow(0, "_ArchTick");
        let _ = app.update(Message::DimStyleDlg(DsMsg::Ok));
        assert_eq!(style(&app, &name).dimblk_name, "_ArchTick");
        let _ = app.update(Message::DimStyleDlg(DsMsg::Modify));
        app.ds_set_arrow(0, "");
        let _ = app.update(Message::DimStyleDlg(DsMsg::Ok));
        let ds = style(&app, &name);
        assert!(ds.dimblk.is_null() && ds.dimblk1.is_null() && ds.dimblk2.is_null());
        assert_eq!([&ds.dimblk_name, &ds.dimblk1_name, &ds.dimblk2_name], ["", "", ""]);
    }

    #[test]
    fn the_text_fill_goes_back_to_background_and_none() {
        let (mut app, name) = modify_face();
        for (pick, fill) in [
            (DsMsg::Color("fill", document::types::Color::Index(1)), 2),
            (DsMsg::Set("fill", "background".into()), 1),
            (DsMsg::Set("fill", "none".into()), 0),
        ] {
            let _ = app.update(Message::DimStyleDlg(pick));
            let _ = app.update(Message::DimStyleDlg(DsMsg::Ok));
            assert_eq!(style(&app, &name).dimtfill, fill);
            let _ = app.update(Message::DimStyleDlg(DsMsg::Modify));
        }
    }

    #[test]
    fn a_factor_box_refuses_a_unit_name() {
        let (mut app, name) = modify_face();
        let before = style(&app, &name).dimlfac;
        typed(&mut app, "dimlfac", "2m");
        let _ = app.update(Message::DimStyleDlg(DsMsg::Ok));
        assert!(app.style_dialogs.dsd.edit.is_some(), "OK refuses the face");
        assert_eq!(style(&app, &name).dimlfac, before);
        let jog = style(&app, &name).dimjogang;
        typed(&mut app, "dimlfac", "=1/2");
        let _ = app.update(Message::DimStyleDlg(DsMsg::Ok));
        let ds = style(&app, &name);
        assert!((ds.dimlfac - 0.5).abs() < 1e-9);
        // The jog angle shown in degrees reads back as degrees in a drawing
        // that shows grads.
        assert!((ds.dimjogang - jog).abs() < 1e-9, "{} {jog}", ds.dimjogang);
    }
}
