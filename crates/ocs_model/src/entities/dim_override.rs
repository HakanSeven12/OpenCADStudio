//! Per-object dimension-variable overrides.
//!
//! A leader (or dimension) that departs from its dimension style stores the
//! changed variables in the standard `ACAD` XDATA record, identified by a
//! leading `DSTYLE` string, as a list of (dimvar group code, value) pairs wrapped
//! in `{ }` control strings. Both the renderer and the properties panel prefer
//! an override over the style default, so editing one of these rows writes here
//! and the change round-trips to file.

use document::entities::EntityCommon;
use document::types::Color;
use document::xdata::{ExtendedData, XDataValue};
use document::{Document, EntityType, Handle};

// DXF group codes of the dimension variables surfaced on the leader panel.
pub const DIMSCALE: i16 = 40; // overall scale       (real)
pub const DIMPOST: i16 = 3;
pub const DIMAPOST: i16 = 4;
pub const DIMASZ: i16 = 41; // arrow size          (real)
pub const DIMTAD: i16 = 77; // text vertical pos   (int16)
pub const DIMCLRD: i16 = 176; // dim line colour     (int16 = ACI index)
pub const DIMGAP: i16 = 147; // text offset / gap   (real)
pub const DIMLWD: i16 = 371; // dim line lineweight (int16)
pub const DIMLDRBLK: i16 = 341; // leader arrow block  (handle)
pub const DIMEXO: i16 = 42;
pub const DIMDLI: i16 = 43;
pub const DIMEXE: i16 = 44;
pub const DIMRND: i16 = 45;
pub const DIMDLE: i16 = 46;
pub const DIMTP: i16 = 47;
pub const DIMTM: i16 = 48;
pub const DIMFXL: i16 = 49;
pub const DIMJOGANG: i16 = 50;
pub const DIMTOL: i16 = 71;
pub const DIMLIM: i16 = 72;
pub const DIMTIH: i16 = 73;
pub const DIMTOH: i16 = 74;
pub const DIMSE1: i16 = 75;
pub const DIMSE2: i16 = 76;
pub const DIMZIN: i16 = 78;
pub const DIMAZIN: i16 = 79;
pub const DIMARCSYM: i16 = 90;
pub const DIMTXT: i16 = 140;
pub const DIMCEN: i16 = 141;
pub const DIMTSZ: i16 = 142;
pub const DIMALTF: i16 = 143;
pub const DIMLFAC: i16 = 144;
pub const DIMTVP: i16 = 145;
pub const DIMTFAC: i16 = 146;
pub const DIMALTRND: i16 = 148;
pub const DIMALT: i16 = 170;
pub const DIMALTD: i16 = 171;
pub const DIMTOFL: i16 = 172;
pub const DIMSAH: i16 = 173;
pub const DIMTIX: i16 = 174;
pub const DIMSOXD: i16 = 175;
pub const DIMCLRE: i16 = 177;
pub const DIMCLRT: i16 = 178;
pub const DIMADEC: i16 = 179;
pub const DIMDEC: i16 = 271;
pub const DIMTDEC: i16 = 272;
pub const DIMALTU: i16 = 273;
pub const DIMALTTD: i16 = 274;
pub const DIMAUNIT: i16 = 275;
pub const DIMFRAC: i16 = 276;
pub const DIMLUNIT: i16 = 277;
pub const DIMDSEP: i16 = 278;
pub const DIMTMOVE: i16 = 279;
pub const DIMJUST: i16 = 280;
pub const DIMSD1: i16 = 281;
pub const DIMSD2: i16 = 282;
pub const DIMTOLJ: i16 = 283;
pub const DIMTZIN: i16 = 284;
pub const DIMALTZ: i16 = 285;
pub const DIMALTTZ: i16 = 286;
pub const DIMUPT: i16 = 288;
pub const DIMATFIT: i16 = 289;
pub const DIMFXLON: i16 = 290;
pub const DIMTFILL: i16 = 69;
pub const DIMTFILLCLR: i16 = 70;
pub const DIMTXTDIRECTION: i16 = 294;
pub const DIMALTMZF: i16 = 295;
pub const DIMALTMZS: i16 = 296;
pub const DIMMZF: i16 = 297;
pub const DIMMZS: i16 = 298;
pub const DIMTALN: i16 = 392;
pub const DIMTXSTY: i16 = 340;
pub const DIMBLK: i16 = 342;
pub const DIMBLK1: i16 = 343;
pub const DIMBLK2: i16 = 344;
pub const DIMLTYPE: i16 = 345;
pub const DIMLTEX1: i16 = 346;
pub const DIMLTEX2: i16 = 347;
pub const DIMLWE: i16 = 372;

/// Every (code, value) override present in the `ACAD`/`DSTYLE` record.
pub fn pairs(xd: &ExtendedData) -> Vec<(i16, XDataValue)> {
    let values = xd
        .get_record("ACAD")
        .and_then(|rec| match rec.values.first() {
            Some(XDataValue::String(name)) if name == "DSTYLE" => Some(&rec.values[1..]),
            _ => None,
        })
        // Retain compatibility with records produced by older OCS versions.
        .or_else(|| {
            xd.get_record("ACAD_DSTYLE")
                .map(|rec| rec.values.as_slice())
        });
    let Some(values) = values else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut it = values.iter();
    // The record is a flat stream: a 1070 code marker followed by its typed
    // value, bracketed by 1002 "{" / "}" control strings (which are skipped).
    while let Some(v) = it.next() {
        if let XDataValue::Integer16(code) = v {
            if let Some(val) = it.next() {
                out.push((*code, val.clone()));
            }
        }
    }
    out
}

/// The real-valued override for `code`, if present.
pub fn real(xd: &ExtendedData, code: i16) -> Option<f64> {
    pairs(xd)
        .into_iter()
        .find(|(c, _)| *c == code)
        .and_then(|(_, v)| match v {
            XDataValue::Real(r) | XDataValue::Distance(r) | XDataValue::ScaleFactor(r) => Some(r),
            _ => None,
        })
}

/// The 16-bit-integer override for `code`, if present.
pub fn int(xd: &ExtendedData, code: i16) -> Option<i16> {
    pairs(xd)
        .into_iter()
        .find(|(c, _)| *c == code)
        .and_then(|(_, v)| match v {
            XDataValue::Integer16(n) => Some(n),
            _ => None,
        })
}

/// The colour override for `code`, if present. Dim-colour overrides are stored
/// as an ACI index (the same `int16` slot the dimension style uses), so this
/// decodes it back into a `Color` (0 = ByBlock, 256 = ByLayer, else indexed).
pub fn color(xd: &ExtendedData, code: i16) -> Option<Color> {
    int(xd, code).map(Color::from_index)
}

/// The handle-valued override for `code`, if present.
pub fn handle(xd: &ExtendedData, code: i16) -> Option<Handle> {
    pairs(xd)
        .into_iter()
        .find(|(c, _)| *c == code)
        .and_then(|(_, v)| match v {
            XDataValue::Handle(h) => Some(h),
            _ => None,
        })
}

pub fn string(xd: &ExtendedData, code: i16) -> Option<String> {
    pairs(xd)
        .into_iter()
        .find(|(c, _)| *c == code)
        .and_then(|(_, value)| match value {
            XDataValue::String(text) => Some(text),
            _ => None,
        })
}

fn write_pairs(doc: &mut Document, handle: Handle, pairs: Vec<(i16, XDataValue)>) {
    let Some(entity) = doc.get_entity(handle) else {
        return;
    };
    let use_canonical_record = entity
        .common()
        .extended_data
        .get_record("ACAD")
        .map(|rec| {
            matches!(
                rec.values.first(),
                Some(XDataValue::String(name)) if name == "DSTYLE"
            )
        })
        .unwrap_or(true);

    let mut values = if pairs.is_empty() {
        None
    } else {
        let mut vals = vec![XDataValue::ControlString("{".to_string())];
        for (code, value) in pairs {
            vals.push(XDataValue::Integer16(code));
            vals.push(value);
        }
        vals.push(XDataValue::ControlString("}".to_string()));
        Some(vals)
    };

    if use_canonical_record {
        if let Some(vals) = &mut values {
            vals.insert(0, XDataValue::String("DSTYLE".to_string()));
        }
        crate::entities::dispatch::set_entity_xdata(doc, handle, "ACAD_DSTYLE", None);
        crate::entities::dispatch::set_entity_xdata(doc, handle, "ACAD", values);
    } else {
        // Preserve unrelated Autodesk XDATA already occupying the ACAD record.
        crate::entities::dispatch::set_entity_xdata(doc, handle, "ACAD_DSTYLE", values);
    }
}

/// Replace every dimension-variable override on entity `handle`.
pub fn replace(doc: &mut Document, handle: Handle, values: Vec<(i16, XDataValue)>) {
    write_pairs(doc, handle, values);
}

/// Set — or, with `value: None`, clear — a single override on entity `handle`,
/// leaving the other overrides in the record untouched. Clearing the last one
/// drops the whole `ACAD`/`DSTYLE` record. Legacy `ACAD_DSTYLE` records written
/// by older OCS versions are migrated when the canonical `ACAD` slot is free.
pub fn set(doc: &mut Document, handle: Handle, code: i16, value: Option<XDataValue>) {
    let Some(entity) = doc.get_entity(handle) else {
        return;
    };
    let kept = with_pair(pairs(&entity.common().extended_data), code, value);
    write_pairs(doc, handle, kept);
}

/// `pairs` with `code` set to `value` in its own place (appended when new),
/// or removed with `None`. Rewriting an override keeps the record's order,
/// so a dimension refreshed to the same values compares equal to what it was.
fn with_pair(
    mut pairs: Vec<(i16, XDataValue)>,
    code: i16,
    value: Option<XDataValue>,
) -> Vec<(i16, XDataValue)> {
    let at = pairs.iter().position(|(c, _)| *c == code);
    match (at, value) {
        (Some(i), Some(v)) => pairs[i].1 = v,
        (Some(i), None) => {
            pairs.remove(i);
        }
        (None, Some(v)) => pairs.push((code, v)),
        (None, None) => {}
    }
    pairs
}

/// Set — or, with `value: None`, clear — a single override on an entity that
/// is **not yet in the document** (a command's pending commit), leaving the
/// other overrides intact.
///
/// The document-backed [`set`] additionally registers the `ACAD` APPID; that
/// APPID is present in every drawing OCS writes, and committing the entity
/// goes through the normal add path, so an uncommitted write needs no
/// document. Keeping the override on the entity means it is part of the single
/// committed object and rides the ordinary undo/redo history.
pub fn set_on_entity(entity: &mut EntityType, code: i16, value: Option<XDataValue>) {
    set_on_common(entity.common_mut(), code, value);
}

/// [`set_on_entity`] for an entity reached through its own type, such as a
/// `Dimension` rather than its `EntityType`.
pub fn set_on_common(common: &mut EntityCommon, code: i16, value: Option<XDataValue>) {
    let kept = with_pair(pairs(&common.extended_data), code, value);

    let legacy = common.extended_data.get_record("ACAD_DSTYLE").is_some()
        && common.extended_data.get_record("ACAD").is_some_and(
            |rec| !matches!(rec.values.first(), Some(XDataValue::String(n)) if n == "DSTYLE"),
        );
    let app = if legacy { "ACAD_DSTYLE" } else { "ACAD" };

    let values = if kept.is_empty() {
        None
    } else {
        let mut vals = Vec::new();
        if !legacy {
            vals.push(XDataValue::String("DSTYLE".to_string()));
        }
        vals.push(XDataValue::ControlString("{".to_string()));
        for (code, value) in kept {
            vals.push(XDataValue::Integer16(code));
            vals.push(value);
        }
        vals.push(XDataValue::ControlString("}".to_string()));
        Some(vals)
    };

    // The new record takes the old one's place among the entity's records.
    let mut record = values.map(|vals| {
        let mut record = document::xdata::ExtendedDataRecord::new(app);
        for v in vals {
            record.add_value(v);
        }
        record
    });
    let mut rebuilt = ExtendedData::new();
    for existing in common.extended_data.records() {
        let replaced = existing.application_name == app
            || (!legacy && existing.application_name == "ACAD_DSTYLE");
        if !replaced {
            rebuilt.add_record(existing.clone());
        } else if let Some(record) = record.take() {
            rebuilt.add_record(record);
        }
    }
    if let Some(record) = record {
        rebuilt.add_record(record);
    }
    rebuilt.raw_dwg_eed = common.extended_data.raw_dwg_eed.clone();
    common.extended_data = rebuilt;
}

/// The style fields a dimension-variable override can replace, by group code:
/// reals, integers, switches, handles and strings.
macro_rules! style_vars {
    ($m:ident) => {
        $m!(real: dimscale DIMSCALE, dimasz DIMASZ, dimexo DIMEXO, dimdli DIMDLI, dimexe DIMEXE,
            dimrnd DIMRND, dimdle DIMDLE, dimtp DIMTP, dimtm DIMTM, dimfxl DIMFXL,
            dimjogang DIMJOGANG, dimtxt DIMTXT, dimcen DIMCEN, dimtsz DIMTSZ, dimaltf DIMALTF,
            dimlfac DIMLFAC, dimtvp DIMTVP, dimtfac DIMTFAC, dimgap DIMGAP, dimaltrnd DIMALTRND,
            dimaltmzf DIMALTMZF, dimmzf DIMMZF;
        flag: dimtol DIMTOL, dimlim DIMLIM, dimtih DIMTIH, dimtoh DIMTOH, dimse1 DIMSE1,
            dimse2 DIMSE2, dimalt DIMALT, dimtofl DIMTOFL, dimsah DIMSAH, dimtix DIMTIX,
            dimsoxd DIMSOXD, dimsd1 DIMSD1, dimsd2 DIMSD2, dimupt DIMUPT, dimfxlon DIMFXLON,
            dimtxtdirection DIMTXTDIRECTION;
        int: dimzin DIMZIN, dimtad DIMTAD, dimazin DIMAZIN, dimarcsym DIMARCSYM, dimclrd DIMCLRD,
            dimclre DIMCLRE, dimclrt DIMCLRT, dimadec DIMADEC, dimaltd DIMALTD, dimdec DIMDEC,
            dimtdec DIMTDEC, dimaltu DIMALTU, dimalttd DIMALTTD, dimaunit DIMAUNIT,
            dimfrac DIMFRAC, dimlunit DIMLUNIT, dimdsep DIMDSEP, dimtmove DIMTMOVE,
            dimjust DIMJUST, dimtolj DIMTOLJ, dimtzin DIMTZIN, dimaltz DIMALTZ,
            dimalttz DIMALTTZ, dimatfit DIMATFIT, dimtfill DIMTFILL, dimtfillclr DIMTFILLCLR,
            dimlwd DIMLWD, dimlwe DIMLWE;
        handle: dimldrblk DIMLDRBLK, dimblk DIMBLK, dimblk1 DIMBLK1, dimblk2 DIMBLK2,
            dimltex_handle DIMLTYPE, dimltex1_handle DIMLTEX1, dimltex2_handle DIMLTEX2,
            dimtxsty_handle DIMTXSTY;
        text: dimpost DIMPOST, dimapost DIMAPOST, dimaltmzs DIMALTMZS, dimmzs DIMMZS)
    };
}

/// `style` with the override `pairs` laid over it. A text style override
/// carries a handle; its name is the caller's to resolve.
pub fn apply_pairs(style: &mut document::tables::DimStyle, pairs: &[(i16, XDataValue)]) {
    macro_rules! apply {
        (real: $($r:ident $rc:ident),*; flag: $($f:ident $fc:ident),*;
         int: $($i:ident $ic:ident),*; handle: $($h:ident $hc:ident),*;
         text: $($t:ident $tc:ident),*) => {
            for (code, value) in pairs {
                match (*code, value) {
                    $(($rc, XDataValue::Real(v) | XDataValue::Distance(v)
                        | XDataValue::ScaleFactor(v)) => style.$r = *v,)*
                    $(($fc, XDataValue::Integer16(v)) => style.$f = *v != 0,)*
                    $(($ic, XDataValue::Integer16(v)) => style.$i = *v,)*
                    $(($hc, XDataValue::Handle(v)) => style.$h = *v,)*
                    $(($tc, XDataValue::String(v)) => style.$t = v.clone(),)*
                    _ => {}
                }
            }
        };
    }
    style_vars!(apply);
}

/// The overrides that turn `base` into `edited`, in group-code order.
pub fn diff_pairs(
    base: &document::tables::DimStyle,
    edited: &document::tables::DimStyle,
) -> Vec<(i16, XDataValue)> {
    let mut out = Vec::new();
    macro_rules! diff {
        (real: $($r:ident $rc:ident),*; flag: $($f:ident $fc:ident),*;
         int: $($i:ident $ic:ident),*; handle: $($h:ident $hc:ident),*;
         text: $($t:ident $tc:ident),*) => {
            $(if (base.$r - edited.$r).abs() > 1e-12 {
                out.push(($rc, XDataValue::Real(edited.$r)));
            })*
            $(if base.$f != edited.$f {
                out.push(($fc, XDataValue::Integer16(i16::from(edited.$f))));
            })*
            $(if base.$i != edited.$i {
                out.push(($ic, XDataValue::Integer16(edited.$i)));
            })*
            $(if base.$h != edited.$h {
                out.push(($hc, XDataValue::Handle(edited.$h)));
            })*
            $(if base.$t != edited.$t {
                out.push(($tc, XDataValue::String(edited.$t.clone())));
            })*
        };
    }
    style_vars!(diff);
    out.sort_by_key(|(code, _)| *code);
    out
}

pub fn property_real_code(field: &str) -> Option<i16> {
    Some(match field {
        "dim_arrow_size" => DIMASZ,
        "dim_line_ext" => DIMDLE,
        "dim_ext_line_ext" => DIMEXE,
        "dim_ext_line_offset" => DIMEXO,
        "dim_ext_line_fixed_length" => DIMFXL,
        "dim_text_height" => DIMTXT,
        "dim_text_offset" => DIMGAP,
        "dim_scale_overall" => DIMSCALE,
        "dim_roundoff" => DIMRND,
        "dim_scale_linear" => DIMLFAC,
        "dim_alt_scale_factor" => DIMALTF,
        "dim_alt_sub_units_scale" => DIMALTMZF,
        "dim_alt_roundoff" => DIMALTRND,
        "dim_sub_units_scale" => DIMMZF,
        "dim_tolerance_limit_lower" => DIMTM,
        "dim_tolerance_limit_upper" => DIMTP,
        "dim_tolerance_text_height" => DIMTFAC,
        _ => return None,
    })
}

/// How a typed value of a real `dim_*` row reads: the sizes as lengths in
/// the drawing unit, the scales and the tolerance height as factors, as
/// [`real_var_kind`] reads their variables. The rows show a plain decimal,
/// which reads back the same with either kind.
fn property_real_kind(field: &str) -> crate::entities::common::PropKind {
    use crate::entities::common::PropKind;
    match field {
        "dim_scale_overall"
        | "dim_scale_linear"
        | "dim_alt_scale_factor"
        | "dim_alt_sub_units_scale"
        | "dim_alt_roundoff"
        | "dim_sub_units_scale"
        | "dim_tolerance_text_height" => PropKind::Factor,
        _ => PropKind::Length,
    }
}

pub fn property_int_code(field: &str) -> Option<i16> {
    Some(match field {
        "dim_line_lineweight" => DIMLWD,
        "dim_ext_line_lineweight" => DIMLWE,
        "dim_ext_line_fixed" => DIMFXLON,
        "dim_text_pos_vert" => DIMTAD,
        "dim_text_pos_hor" => DIMJUST,
        "dim_text_outside_align" => DIMTOH,
        "dim_text_inside_align" => DIMTIH,
        "dim_fit" => DIMATFIT,
        "dim_text_inside" => DIMTIX,
        "dim_text_movement" => DIMTMOVE,
        "dim_line_forced" => DIMTOFL,
        "dim_line_inside" => DIMSOXD,
        "dim_units" => DIMLUNIT,
        "dim_precision" => DIMDEC,
        "dim_angle_units" => DIMAUNIT,
        "dim_angle_precision" => DIMADEC,
        "dim_decimal_separator" => DIMDSEP,
        "dim_fractional_type" => DIMFRAC,
        "dim_text_view_direction" => DIMTXTDIRECTION,
        "dim_alt_enabled" => DIMALT,
        "dim_alt_format" => DIMALTU,
        "dim_alt_precision" => DIMALTD,
        "dim_alt_tolerance_precision" => DIMALTTD,
        "dim_tolerance_precision" => DIMTDEC,
        "dim_tolerance_pos_vert" => DIMTOLJ,
        "dim_tolerance_alignment" => DIMTALN,
        "dim_arc_symbol" => DIMARCSYM,
        _ => return None,
    })
}

pub fn property_string_code(field: &str) -> Option<i16> {
    Some(match field {
        "dim_sub_units_suffix" => DIMMZS,
        "dim_alt_sub_units_suffix" => DIMALTMZS,
        _ => return None,
    })
}

macro_rules! named_vars {
    ($($kind:ident: $($code:ident),+;)+) => {
        &[$($((stringify!($code), $code, VarKind::$kind),)+)+]
    };
}

/// How a dimension variable's override value is stored in the record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VarKind {
    Real,
    Int,
    Text,
}

/// The variables DIMOVERRIDE accepts by name. Block, linetype and text-style
/// variables are stored as handles and are set from the Properties panel.
const NAMED_VARS: &[(&str, i16, VarKind)] = named_vars! {
    Real: DIMSCALE, DIMASZ, DIMEXO, DIMDLI, DIMEXE, DIMRND, DIMDLE, DIMTP, DIMTM, DIMFXL,
        DIMJOGANG, DIMTXT, DIMCEN, DIMTSZ, DIMALTF, DIMLFAC, DIMTVP, DIMTFAC, DIMGAP,
        DIMALTRND, DIMALTMZF, DIMMZF;
    Int: DIMTOL, DIMLIM, DIMTIH, DIMTOH, DIMSE1, DIMSE2, DIMALT, DIMTOFL, DIMSAH, DIMTIX,
        DIMSOXD, DIMSD1, DIMSD2, DIMUPT, DIMFXLON, DIMTXTDIRECTION, DIMZIN, DIMTAD, DIMAZIN,
        DIMARCSYM, DIMCLRD, DIMCLRE, DIMCLRT, DIMADEC, DIMALTD, DIMDEC, DIMTDEC, DIMALTU,
        DIMALTTD, DIMAUNIT, DIMFRAC, DIMLUNIT, DIMDSEP, DIMTMOVE, DIMJUST, DIMTOLJ, DIMTZIN,
        DIMALTZ, DIMALTTZ, DIMATFIT, DIMTFILL, DIMTFILLCLR, DIMLWD, DIMLWE, DIMTALN;
    Text: DIMPOST, DIMAPOST, DIMALTMZS, DIMMZS;
};

/// The number that `style` holds for the real variable stored under `code`.
/// `None` for a variable that is not a real number.
pub fn style_real(style: &document::tables::DimStyle, code: i16) -> Option<f64> {
    Some(match code {
        DIMSCALE => style.dimscale,
        DIMASZ => style.dimasz,
        DIMEXO => style.dimexo,
        DIMDLI => style.dimdli,
        DIMEXE => style.dimexe,
        DIMRND => style.dimrnd,
        DIMDLE => style.dimdle,
        DIMTP => style.dimtp,
        DIMTM => style.dimtm,
        DIMFXL => style.dimfxl,
        DIMJOGANG => style.dimjogang,
        DIMTXT => style.dimtxt,
        DIMCEN => style.dimcen,
        DIMTSZ => style.dimtsz,
        DIMALTF => style.dimaltf,
        DIMLFAC => style.dimlfac,
        DIMTVP => style.dimtvp,
        DIMTFAC => style.dimtfac,
        DIMGAP => style.dimgap,
        DIMALTRND => style.dimaltrnd,
        DIMALTMZF => style.dimaltmzf,
        DIMMZF => style.dimmzf,
        _ => return None,
    })
}

/// The kind of the real variable stored under `code`.
fn real_code_kind(code: i16) -> Option<super::entry::EntryKind> {
    variable_for_code(code).and_then(|(name, _)| real_var_kind(name))
}

/// How a prompt shows `value` of the real variable stored under `code`: a
/// size as a length in the drawing's units (`<1'-6">`), a factor with every
/// place of LUPREC (`<1.0000>`), the jog angle as plain degrees. The text is
/// rounded, so it never goes back in as the value: see [`exact_text`].
pub fn real_text(code: i16, value: f64) -> String {
    use super::entry::{EntryKind, LENGTH};
    match real_code_kind(code) {
        Some(LENGTH) => super::prompt_values::length(value),
        Some(EntryKind::Angle) => super::prompt_values::decimal(value.to_degrees()),
        _ => super::prompt_values::decimal(value),
    }
}

/// `value` of the real variable stored under `code` in full, as
/// [`read_real`] reads it back.
pub fn exact_text(code: i16, value: f64) -> String {
    match real_code_kind(code) {
        Some(super::entry::EntryKind::Angle) => value.to_degrees().to_string(),
        _ => value.to_string(),
    }
}

/// How SETVAR and DIMOVERRIDE show a variable's current value: reals as
/// [`real_text`] does, colours by name for ByBlock and ByLayer.
pub fn style_value_text(style: &document::tables::DimStyle, code: i16) -> Option<String> {
    fn color_name(index: i16) -> String {
        match index {
            0 => "BYBLOCK".to_string(),
            256 => "BYLAYER".to_string(),
            other => other.to_string(),
        }
    }
    if let Some(value) = style_real(style, code) {
        return Some(real_text(code, value));
    }
    Some(match code {
        DIMTOL => i16::from(style.dimtol).to_string(),
        DIMLIM => i16::from(style.dimlim).to_string(),
        DIMTIH => i16::from(style.dimtih).to_string(),
        DIMTOH => i16::from(style.dimtoh).to_string(),
        DIMSE1 => i16::from(style.dimse1).to_string(),
        DIMSE2 => i16::from(style.dimse2).to_string(),
        DIMALT => i16::from(style.dimalt).to_string(),
        DIMTOFL => i16::from(style.dimtofl).to_string(),
        DIMSAH => i16::from(style.dimsah).to_string(),
        DIMTIX => i16::from(style.dimtix).to_string(),
        DIMSOXD => i16::from(style.dimsoxd).to_string(),
        DIMSD1 => i16::from(style.dimsd1).to_string(),
        DIMSD2 => i16::from(style.dimsd2).to_string(),
        DIMUPT => i16::from(style.dimupt).to_string(),
        DIMFXLON => i16::from(style.dimfxlon).to_string(),
        DIMTXTDIRECTION => i16::from(style.dimtxtdirection).to_string(),
        DIMZIN => style.dimzin.to_string(),
        DIMTAD => style.dimtad.to_string(),
        DIMAZIN => style.dimazin.to_string(),
        DIMARCSYM => style.dimarcsym.to_string(),
        DIMADEC => style.dimadec.to_string(),
        DIMALTD => style.dimaltd.to_string(),
        DIMDEC => style.dimdec.to_string(),
        DIMTDEC => style.dimtdec.to_string(),
        DIMALTU => style.dimaltu.to_string(),
        DIMALTTD => style.dimalttd.to_string(),
        DIMAUNIT => style.dimaunit.to_string(),
        DIMFRAC => style.dimfrac.to_string(),
        DIMLUNIT => style.dimlunit.to_string(),
        DIMDSEP => style.dimdsep.to_string(),
        DIMTMOVE => style.dimtmove.to_string(),
        DIMJUST => style.dimjust.to_string(),
        DIMTOLJ => style.dimtolj.to_string(),
        DIMTZIN => style.dimtzin.to_string(),
        DIMALTZ => style.dimaltz.to_string(),
        DIMALTTZ => style.dimalttz.to_string(),
        DIMATFIT => style.dimatfit.to_string(),
        DIMTFILL => style.dimtfill.to_string(),
        DIMLWD => style.dimlwd.to_string(),
        DIMLWE => style.dimlwe.to_string(),
        DIMCLRD => color_name(style.dimclrd),
        DIMCLRE => color_name(style.dimclre),
        DIMCLRT => color_name(style.dimclrt),
        DIMTFILLCLR => color_name(style.dimtfillclr),
        // "<>" is the measurement itself, shown as no suffix.
        DIMPOST => style.dimpost.replace("<>", ""),
        DIMAPOST => style.dimapost.clone(),
        DIMALTMZS => style.dimaltmzs.clone(),
        DIMMZS => style.dimmzs.clone(),
        DIMTALN => "0".to_string(),
        _ => return None,
    })
}

/// The dimension variables DIMOVERRIDE and SETVAR know by name.
pub fn named_var_names() -> impl Iterator<Item = &'static str> {
    NAMED_VARS.iter().map(|&(name, _, _)| name)
}

/// The name of the variable stored under `code`, if it is one of the
/// variables DIMOVERRIDE knows by name.
pub fn variable_for_code(code: i16) -> Option<(&'static str, VarKind)> {
    NAMED_VARS
        .iter()
        .find(|(_, known, _)| *known == code)
        .map(|&(name, _, kind)| (name, kind))
}

/// The name of the variable stored as a handle under `code`: a text style, an
/// arrow block or a linetype.
pub fn handle_variable(code: i16) -> Option<&'static str> {
    Some(match code {
        DIMTXSTY => "DIMTXSTY",
        DIMLDRBLK => "DIMLDRBLK",
        DIMBLK => "DIMBLK",
        DIMBLK1 => "DIMBLK1",
        DIMBLK2 => "DIMBLK2",
        DIMLTYPE => "DIMLTYPE",
        DIMLTEX1 => "DIMLTEX1",
        DIMLTEX2 => "DIMLTEX2",
        _ => return None,
    })
}

/// The group code and storage kind of the dimension variable `name`.
pub fn named_var(name: &str) -> Option<(i16, VarKind)> {
    NAMED_VARS
        .iter()
        .find(|(var, _, _)| var.eq_ignore_ascii_case(name.trim()))
        .map(|&(_, code, kind)| (code, kind))
}

/// How a typed value of the real dimension variable `name` reads: a size
/// in the drawing's unit (unit names convert), a factor (arithmetic, no unit
/// name), or the jog angle, which [`read_real`] reads in degrees. `None` for
/// a variable that is not a real number.
pub fn real_var_kind(name: &str) -> Option<super::entry::EntryKind> {
    use super::entry::{EntryKind, LENGTH};
    match name.trim().to_ascii_uppercase().as_str() {
        "DIMASZ" | "DIMCEN" | "DIMDLE" | "DIMDLI" | "DIMEXE" | "DIMEXO" | "DIMFXL" | "DIMGAP"
        | "DIMRND" | "DIMTM" | "DIMTP" | "DIMTSZ" | "DIMTXT" => Some(LENGTH),
        "DIMJOGANG" => Some(EntryKind::Angle),
        "DIMALTF" | "DIMALTMZF" | "DIMALTRND" | "DIMLFAC" | "DIMMZF" | "DIMSCALE" | "DIMTFAC"
        | "DIMTVP" => Some(EntryKind::Scalar),
        _ => None,
    }
}

/// The jog angles that a style can have, in degrees: what the Dimension Style
/// Manager takes, and what a saved drawing can hold.
pub const JOG_DEGREES: std::ops::RangeInclusive<f64> = 5.0..=90.0;

/// A typed value of the real variable `name`, as the style holds it. The kind
/// is the one of [`real_var_kind`]. A style holds the jog angle in radians,
/// but it is typed in degrees whatever the drawing's angle unit; an angle
/// unit name converts (`50g`).
pub fn read_real(name: &str, text: &str) -> Option<f64> {
    use super::entry::{parse_entry, EntryKind};
    match real_var_kind(name) {
        Some(EntryKind::Angle) => super::common::parse_typed_degrees(text).and_then(|degrees| {
            // A converted unit can end just past the range: `100g` is
            // 90.00000000000001.
            let inside = degrees.clamp(*JOG_DEGREES.start(), *JOG_DEGREES.end());
            ((degrees - inside).abs() < 1e-9).then(|| inside.to_radians())
        }),
        kind => parse_entry(text, kind.unwrap_or(EntryKind::Scalar)).ok(),
    }
    .filter(|value| value.is_finite())
}

/// Whether the real variable `name` can hold `value`: a text height or a unit
/// factor needs a size, and an arrow, a gap line or a rounding step cannot be
/// below 0. DIMSCALE 0 is the scale of the layout. DIMGAP, DIMCEN, DIMTVP and
/// the tolerances have a meaning below 0.
fn in_range(name: &str, value: f64) -> bool {
    match name.to_ascii_uppercase().as_str() {
        "DIMTXT" | "DIMTFAC" | "DIMALTF" => value > 0.0,
        "DIMLFAC" => value != 0.0,
        "DIMSCALE" | "DIMASZ" | "DIMEXO" | "DIMEXE" | "DIMFXL" | "DIMDLE" | "DIMDLI"
        | "DIMTSZ" | "DIMRND" | "DIMALTRND" => value >= 0.0,
        _ => true,
    }
}

/// Parse a typed value for the variable `name` of `kind` into its record
/// value. A real value reads as [`read_real`] says (a size takes unit
/// names, a factor arithmetic); a whole number takes arithmetic (`=2*4`).
/// ON/OFF are read as 1/0 so switch variables can be typed either way.
pub fn parse_var_value(name: &str, kind: VarKind, text: &str) -> Option<XDataValue> {
    use super::entry::{parse_entry, EntryKind};
    let text = text.trim();
    match kind {
        VarKind::Real => read_real(name, text)
            .filter(|value| in_range(name, *value))
            .map(XDataValue::Real),
        VarKind::Int => parse_entry(text, EntryKind::Count)
            .ok()
            .filter(|v| (f64::from(i16::MIN)..=f64::from(i16::MAX)).contains(v))
            .map(|v| v as i16)
            .or_else(|| yes(text))
            .or_else(|| color_keyword(text))
            .map(XDataValue::Integer16),
        VarKind::Text => Some(XDataValue::String(text.to_string())),
    }
}

/// A colour typed by name, as DIMOVERRIDE shows ByBlock and ByLayer.
fn color_keyword(value: &str) -> Option<i16> {
    match value.trim().to_ascii_uppercase().as_str() {
        "BYBLOCK" => Some(0),
        "BYLAYER" => Some(256),
        _ => None,
    }
}

fn yes(value: &str) -> Option<i16> {
    match value.trim().to_ascii_lowercase().as_str() {
        "yes" | "on" | "true" | "1" => Some(1),
        "no" | "off" | "false" | "0" => Some(0),
        _ => None,
    }
}

fn inherited_int(doc: &Document, handle: Handle, code: i16) -> i16 {
    let Some(EntityType::Dimension(dimension)) = doc.get_entity(handle) else {
        return 0;
    };
    if let Some(value) = int(&dimension.base().common.extended_data, code) {
        return value;
    }
    let Some(style) = doc.dim_styles.iter().find(|style| {
        style
            .name
            .eq_ignore_ascii_case(&dimension.base().style_name)
            || (dimension.base().style_name.trim().is_empty()
                && style.name.eq_ignore_ascii_case("Standard"))
    }) else {
        return 0;
    };
    match code {
        DIMSAH => style.dimsah as i16,
        DIMSD1 => style.dimsd1 as i16,
        DIMSD2 => style.dimsd2 as i16,
        DIMSE1 => style.dimse1 as i16,
        DIMSE2 => style.dimse2 as i16,
        DIMZIN => style.dimzin,
        DIMALTZ => style.dimaltz,
        DIMTZIN => style.dimtzin,
        DIMALTTZ => style.dimalttz,
        DIMTOL => style.dimtol as i16,
        DIMLIM => style.dimlim as i16,
        DIMALT => style.dimalt as i16,
        DIMAZIN => style.dimazin,
        DIMAUNIT => style.dimaunit,
        DIMADEC => style.dimadec,
        DIMTFILL => style.dimtfill,
        DIMTALN => 0,
        DIMARCSYM => style.dimarcsym,
        _ => 0,
    }
}

fn inherited_handle(doc: &Document, handle: Handle, code: i16) -> Handle {
    let Some(EntityType::Dimension(dimension)) = doc.get_entity(handle) else {
        return Handle::NULL;
    };
    let Some(style) = doc.dim_styles.iter().find(|style| {
        style
            .name
            .eq_ignore_ascii_case(&dimension.base().style_name)
            || (dimension.base().style_name.trim().is_empty()
                && style.name.eq_ignore_ascii_case("Standard"))
    }) else {
        return Handle::NULL;
    };
    let style = crate::entities::dimension::resolved_dimension_style(style, dimension, doc);
    match code {
        DIMBLK => style.dimblk,
        DIMBLK1 => style.dimblk1,
        DIMBLK2 => style.dimblk2,
        _ => Handle::NULL,
    }
}

fn inherited_real(doc: &Document, handle: Handle, code: i16) -> f64 {
    let Some(EntityType::Dimension(dimension)) = doc.get_entity(handle) else {
        return 0.0;
    };
    if let Some(value) = real(&dimension.base().common.extended_data, code) {
        return value;
    }
    let Some(style) = doc.dim_styles.iter().find(|style| {
        style
            .name
            .eq_ignore_ascii_case(&dimension.base().style_name)
            || (dimension.base().style_name.trim().is_empty()
                && style.name.eq_ignore_ascii_case("Standard"))
    }) else {
        return 0.0;
    };
    match code {
        DIMGAP => style.dimgap,
        DIMCEN => style.dimcen,
        DIMTP => style.dimtp,
        DIMTM => style.dimtm,
        _ => 0.0,
    }
}

fn inherited_string(doc: &Document, handle: Handle, code: i16) -> String {
    let Some(EntityType::Dimension(dimension)) = doc.get_entity(handle) else {
        return String::new();
    };
    if let Some(value) = string(&dimension.base().common.extended_data, code) {
        return value;
    }
    let Some(style) = doc.dim_styles.iter().find(|style| {
        style
            .name
            .eq_ignore_ascii_case(&dimension.base().style_name)
            || (dimension.base().style_name.trim().is_empty()
                && style.name.eq_ignore_ascii_case("Standard"))
    }) else {
        return String::new();
    };
    match code {
        DIMPOST => style.dimpost.clone(),
        DIMAPOST => style.dimapost.clone(),
        _ => String::new(),
    }
}

fn split_template(value: &str) -> (&str, &str) {
    value.split_once("<>").unwrap_or(("", value))
}

/// Apply a dimension override row. A changed override lays automatic text
/// out afresh, so e.g. a new DIMTAD moves it off the stored position.
pub fn set_property(doc: &mut Document, handle: Handle, field: &str, value: &str) -> bool {
    let applied = apply_property(doc, handle, field, value);
    if applied {
        if let Some(EntityType::Dimension(dimension)) = doc.get_entity_mut(handle) {
            crate::entities::dimension::reset_automatic_text_position(dimension.base_mut());
        }
    }
    applied
}

fn apply_property(doc: &mut Document, handle: Handle, field: &str, value: &str) -> bool {
    let trimmed = value.trim();
    if field == "dim_center_type" {
        let current = inherited_real(doc, handle, DIMCEN);
        let size = current.abs().max(0.01);
        let value = match trimmed.to_ascii_lowercase().as_str() {
            "none" => 0.0,
            "mark" | "center marks" => size,
            "line" | "centerlines" => -size,
            _ => return false,
        };
        set(doc, handle, DIMCEN, Some(XDataValue::Real(value)));
        return true;
    }
    if field == "dim_center_size" {
        let Some(size) =
            crate::entities::common::parse_prop(trimmed, crate::entities::common::PropKind::Length)
        else {
            return false;
        };
        if !size.is_finite() || size < 0.0 {
            return false;
        }
        let current = inherited_real(doc, handle, DIMCEN);
        let value = if current < 0.0 { -size } else { size };
        set(doc, handle, DIMCEN, Some(XDataValue::Real(value)));
        return true;
    }
    if let Some(applied) = apply_object_property(doc, handle, field, trimmed) {
        return applied;
    }
    let inverse_boolean_code = match field {
        "dim_line_1" => Some(DIMSD1),
        "dim_line_2" => Some(DIMSD2),
        "dim_ext_line_1" => Some(DIMSE1),
        "dim_ext_line_2" => Some(DIMSE2),
        _ => None,
    };
    if let Some(code) = inverse_boolean_code {
        let Some(visible) = yes(trimmed) else {
            return false;
        };
        set(
            doc,
            handle,
            code,
            Some(XDataValue::Integer16((visible == 0) as i16)),
        );
        return true;
    }
    if let Some(applied) = apply_zero_suppression(doc, handle, field, trimmed) {
        return applied;
    }
    if field == "dim_text_fill_color" {
        let mode = match trimmed.to_ascii_lowercase().as_str() {
            "none" => 0,
            "background" => 1,
            "color" => 2,
            _ => return false,
        };
        set(doc, handle, DIMTFILL, Some(XDataValue::Integer16(mode)));
        return true;
    }
    if matches!(
        field,
        "dim_prefix" | "dim_suffix" | "dim_alt_prefix" | "dim_alt_suffix"
    ) {
        let code = if field.starts_with("dim_alt_") {
            DIMAPOST
        } else {
            DIMPOST
        };
        let current = inherited_string(doc, handle, code);
        let (old_prefix, old_suffix) = split_template(&current);
        let (prefix, suffix) = if field.ends_with("prefix") {
            (value, old_suffix)
        } else {
            (old_prefix, value)
        };
        set(
            doc,
            handle,
            code,
            Some(XDataValue::String(format!("{prefix}<>{suffix}"))),
        );
        return true;
    }
    if field == "dim_tolerance_display" {
        return apply_tolerance_display(doc, handle, trimmed);
    }
    if let Some(code) = property_real_code(field) {
        if trimmed.is_empty() {
            set(doc, handle, code, None);
        } else if let Some(number) =
            crate::entities::common::parse_prop(trimmed, property_real_kind(field))
                .filter(|number| number.is_finite())
        {
            let number = if field == "dim_text_offset" && inherited_real(doc, handle, DIMGAP) < 0.0
            {
                -number.abs()
            } else {
                number
            };
            set(doc, handle, code, Some(XDataValue::Real(number)));
        } else {
            return false;
        }
        return true;
    }
    if let Some(code) = property_string_code(field) {
        set(
            doc,
            handle,
            code,
            (!trimmed.is_empty()).then(|| XDataValue::String(value.to_string())),
        );
        return true;
    }
    if let Some(code) = property_int_code(field) {
        let parsed = parse_int_property(field, trimmed);
        let Some(number) = parsed else {
            return false;
        };
        set(doc, handle, code, Some(XDataValue::Integer16(number)));
        return true;
    }
    false
}

/// Show the tolerance as `trimmed` names it: `false` for an unknown name.
fn apply_tolerance_display(doc: &mut Document, handle: Handle, trimmed: &str) -> bool {
    let current_gap = inherited_real(doc, handle, DIMGAP).abs();
    let upper = inherited_real(doc, handle, DIMTP);
    let lower = inherited_real(doc, handle, DIMTM);
    let (tolerance, limits, basic) = match trimmed.to_ascii_lowercase().as_str() {
        "symmetrical" => {
            set(doc, handle, DIMTM, Some(XDataValue::Real(upper)));
            (1, 0, false)
        }
        "deviation" => {
            if (upper - lower).abs() <= 1e-12 {
                let distinct_lower = if upper.abs() > 1e-12 { 0.0 } else { 0.0001 };
                set(doc, handle, DIMTM, Some(XDataValue::Real(distinct_lower)));
            }
            (1, 0, false)
        }
        "limits" => (0, 1, false),
        "basic" => (0, 0, true),
        "none" => (0, 0, false),
        _ => return false,
    };
    set(doc, handle, DIMTOL, Some(XDataValue::Integer16(tolerance)));
    set(doc, handle, DIMLIM, Some(XDataValue::Integer16(limits)));
    let gap = if basic {
        -current_gap.max(0.0001)
    } else {
        current_gap
    };
    set(doc, handle, DIMGAP, Some(XDataValue::Real(gap)));
    true
}

/// The stored number of a row of choices, a precision, a lineweight or a
/// number, `None` when it does not read.
fn parse_int_property(field: &str, trimmed: &str) -> Option<i16> {
    match field {
        "dim_line_lineweight" | "dim_ext_line_lineweight" => parse_lineweight_label(trimmed),
        "dim_precision"
        | "dim_alt_precision"
        | "dim_tolerance_precision"
        | "dim_alt_tolerance_precision" => parse_precision_label(trimmed),
        // "On" is text aligned with its dimension line: the horizontal
        // flag (DIMTIH/DIMTOH) off.
        "dim_text_outside_align" | "dim_text_inside_align" | "dim_line_inside" => {
            yes(trimmed).map(|value| i16::from(value == 0))
        }
        "dim_ext_line_fixed" | "dim_text_inside" | "dim_line_forced" | "dim_alt_enabled" => {
            yes(trimmed)
        }
        "dim_decimal_separator" => trimmed.chars().next().map(|character| character as i16),
        "dim_units" => match trimmed.to_ascii_lowercase().as_str() {
            "scientific" => Some(1),
            "decimal" => Some(2),
            "engineering" => Some(3),
            "architectural" => Some(4),
            "fractional" => Some(5),
            "desktop" => Some(6),
            _ => trimmed.parse().ok(),
        },
        "dim_angle_units" => match trimmed.to_ascii_lowercase().as_str() {
            "decimal degrees" => Some(0),
            "degrees/minutes/seconds" => Some(1),
            "gradians" => Some(2),
            "radians" => Some(3),
            _ => trimmed.parse().ok(),
        },
        "dim_fractional_type" => match trimmed.to_ascii_lowercase().as_str() {
            "horizontal" => Some(0),
            "diagonal" => Some(1),
            "not stacked" => Some(2),
            _ => trimmed.parse().ok(),
        },
        "dim_text_view_direction" => match trimmed.to_ascii_lowercase().as_str() {
            "left-to-right" => Some(0),
            "right-to-left" => Some(1),
            _ => trimmed.parse().ok(),
        },
        "dim_text_pos_vert" => match trimmed.to_ascii_lowercase().as_str() {
            "centered" => Some(0),
            "above" => Some(1),
            "outside" => Some(2),
            "jis" => Some(3),
            "below" => Some(4),
            _ => trimmed.parse().ok(),
        },
        "dim_text_pos_hor" => match trimmed.to_ascii_lowercase().as_str() {
            "centered" => Some(0),
            "at extension line 1" => Some(1),
            "at extension line 2" => Some(2),
            "over extension line 1" => Some(3),
            "over extension line 2" => Some(4),
            _ => trimmed.parse().ok(),
        },
        "dim_fit" => match trimmed.to_ascii_lowercase().as_str() {
            "both text and arrows" => Some(0),
            "arrows" => Some(1),
            "text" => Some(2),
            "best fit" => Some(3),
            _ => trimmed.parse().ok(),
        },
        "dim_text_movement" => match trimmed.to_ascii_lowercase().as_str() {
            "keep dim line with text" => Some(0),
            "move text, add leader" => Some(1),
            "move text, no leader" => Some(2),
            _ => trimmed.parse().ok(),
        },
        "dim_arc_symbol" => match trimmed.to_ascii_lowercase().as_str() {
            "preceding dimension text" => Some(0),
            "above dimension text" => Some(1),
            "none" => Some(2),
            _ => trimmed.parse().ok(),
        },
        "dim_alt_format" => match trimmed.to_ascii_lowercase().as_str() {
            "scientific" => Some(1),
            "decimal" => Some(2),
            "engineering" => Some(3),
            "architectural stacked" => Some(4),
            "fractional stacked" => Some(5),
            "architectural" => Some(6),
            "fractional" => Some(7),
            "desktop" => Some(8),
            _ => trimmed.parse().ok(),
        },
        "dim_tolerance_pos_vert" => match trimmed.to_ascii_lowercase().as_str() {
            "bottom" => Some(0),
            "middle" => Some(1),
            "top" => Some(2),
            _ => trimmed.parse().ok(),
        },
        "dim_tolerance_alignment" => match trimmed.to_ascii_lowercase().as_str() {
            "decimal separator" | "align decimal separators" => Some(0),
            "operational symbols" | "align operational symbols" => Some(1),
            _ => trimmed.parse().ok(),
        },
        _ => trimmed.parse().ok(),
    }
}

/// Apply a row that hides leading or trailing zeros, or zero feet or inches: `None`
/// for any other row.
fn apply_zero_suppression(
    doc: &mut Document,
    handle: Handle,
    field: &str,
    trimmed: &str,
) -> Option<bool> {
    let bit_field = match field {
        "dim_suppress_leading_zeros" => Some((DIMZIN, 4)),
        "dim_suppress_trailing_zeros" => Some((DIMZIN, 8)),
        "dim_alt_suppress_leading_zeros" => Some((DIMALTZ, 4)),
        "dim_alt_suppress_trailing_zeros" => Some((DIMALTZ, 8)),
        "dim_tolerance_suppress_leading_zeros" => Some((DIMTZIN, 4)),
        "dim_tolerance_suppress_trailing_zeros" => Some((DIMTZIN, 8)),
        "dim_alt_tolerance_suppress_leading_zeros" => Some((DIMALTTZ, 4)),
        "dim_alt_tolerance_suppress_trailing_zeros" => Some((DIMALTTZ, 8)),
        "dim_angle_suppress_leading_zeros" => Some((DIMAZIN, 1)),
        "dim_angle_suppress_trailing_zeros" => Some((DIMAZIN, 2)),
        _ => None,
    };
    if let Some((code, bit)) = bit_field {
        let Some(enabled) = yes(trimmed) else {
            return Some(false);
        };
        let current = inherited_int(doc, handle, code);
        let value = if enabled != 0 {
            current | bit
        } else {
            current & !bit
        };
        set(doc, handle, code, Some(XDataValue::Integer16(value)));
        return Some(true);
    }
    let zero_base = match field {
        "dim_suppress_zero_feet" => Some((DIMZIN, true)),
        "dim_suppress_zero_inches" => Some((DIMZIN, false)),
        "dim_alt_suppress_zero_feet" => Some((DIMALTZ, true)),
        "dim_alt_suppress_zero_inches" => Some((DIMALTZ, false)),
        "dim_tolerance_suppress_zero_feet" => Some((DIMTZIN, true)),
        "dim_tolerance_suppress_zero_inches" => Some((DIMTZIN, false)),
        "dim_alt_tolerance_suppress_zero_feet" => Some((DIMALTTZ, true)),
        "dim_alt_tolerance_suppress_zero_inches" => Some((DIMALTTZ, false)),
        _ => None,
    };
    if let Some((code, feet_field)) = zero_base {
        let Some(enabled) = yes(trimmed).map(|value| value != 0) else {
            return Some(false);
        };
        let current = inherited_int(doc, handle, code);
        let mut suppress_feet = matches!(current & 3, 0 | 3);
        let mut suppress_inches = matches!(current & 3, 0 | 2);
        if feet_field {
            suppress_feet = enabled;
        } else {
            suppress_inches = enabled;
        }
        let base = match (suppress_feet, suppress_inches) {
            (true, true) => 0,
            (false, false) => 1,
            (false, true) => 2,
            (true, false) => 3,
        };
        set(
            doc,
            handle,
            code,
            Some(XDataValue::Integer16((current & !3) | base)),
        );
        return Some(true);
    }
    None
}

/// Apply a row that names an arrowhead, a linetype or a text style: `None` for any
/// other row, else whether the name was found.
fn apply_object_property(
    doc: &mut Document,
    handle: Handle,
    field: &str,
    trimmed: &str,
) -> Option<bool> {
    let handle_field = match field {
        "dim_radial_arrow" => Some(DIMLDRBLK),
        "dim_arrowhead_1" => Some(DIMBLK1),
        "dim_arrowhead_2" => Some(DIMBLK2),
        "dim_linetype" => Some(DIMLTYPE),
        "dim_ext_linetype_1" => Some(DIMLTEX1),
        "dim_ext_linetype_2" => Some(DIMLTEX2),
        "dim_text_style" => Some(DIMTXSTY),
        _ => None,
    };
    if let Some(code) = handle_field {
        let resolved = match field {
            "dim_radial_arrow" | "dim_arrowhead_1" | "dim_arrowhead_2" => {
                crate::entities::arrowheads::resolve(doc, trimmed)
            }
            "dim_text_style" => doc
                .text_styles
                .iter()
                .find(|style| style.name == trimmed)
                .map(|style| style.handle),
            _ => doc
                .line_types
                .iter()
                .find(|line_type| line_type.name == trimmed)
                .map(|line_type| line_type.handle),
        };
        let Some(resolved) = resolved else {
            return Some(false);
        };
        // With separate arrows off both ends draw DIMBLK, so a one-end pick
        // turns them on and keeps the other end's arrow. (#1916)
        if matches!(field, "dim_arrowhead_1" | "dim_arrowhead_2")
            && inherited_int(doc, handle, DIMSAH) == 0
        {
            let both = inherited_handle(doc, handle, DIMBLK);
            let other = if code == DIMBLK1 { DIMBLK2 } else { DIMBLK1 };
            set(doc, handle, other, Some(XDataValue::Handle(both)));
            set(doc, handle, DIMSAH, Some(XDataValue::Integer16(1)));
        }
        // A tick size overrides the arrow blocks, so picking an arrow turns
        // the ticks off. (#3679)
        if code != DIMLDRBLK && inherited_real(doc, handle, DIMTSZ) > 0.0 {
            set(doc, handle, DIMTSZ, Some(XDataValue::Real(0.0)));
        }
        set(doc, handle, code, Some(XDataValue::Handle(resolved)));
        return Some(true);
    }
    None
}

fn parse_precision_label(value: &str) -> Option<i16> {
    if let Some(decimals) = value.strip_prefix("0.") {
        return (!decimals.is_empty()
            && decimals.len() <= 8
            && decimals.bytes().all(|digit| digit == b'0'))
        .then_some(decimals.len() as i16);
    }
    value.parse().ok()
}

fn parse_lineweight_label(value: &str) -> Option<i16> {
    match value.trim() {
        "ByLayer" => Some(-1),
        "ByBlock" => Some(-2),
        "Default" => Some(-3),
        value => value
            .trim_end_matches("mm")
            .trim()
            .parse::<f64>()
            .ok()
            .map(|millimetres| (millimetres * 100.0).round() as i16),
    }
}
