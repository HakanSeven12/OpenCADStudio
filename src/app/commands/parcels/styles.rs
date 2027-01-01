//! Parcel and marker styles: what their editing window shows, and writing it
//! back to the style.

use super::*;
use crate::ui::window::parcel_dialogs::{HatchField, MarkerDesign, StyleDetailWindow, StyleEditWindow, StyleField, StyleHatchRow, StyleRow, STYLE_COLORS, STYLE_LINEWEIGHTS};
use document::types::Color;

/// Fields and format options of a parcel name template: the record keeps
/// their codes, the style window shows their names (measured: the record's
/// `<[167804933(2449)]> : <[16809985(2593|2803|2817)]>` shows as
/// `<[Parcel Style Name(CP)]> : <[Parcel Number(Sn|GC|UN)]>`).
const TEMPLATE_FIELDS: &[(&str, &str)] = &[
    ("167804933", "Parcel Style Name"),
    ("16809985", "Parcel Number"),
    ("167804937", "Parcel Site Name"),
    ("67141636", "Parcel Address"),
    ("16809999", "Parcel Tax ID"),
    ("67112990", "Next Counter"),
];
const TEMPLATE_OPTIONS: &[(&str, &str)] = &[("2449", "CP"), ("2593", "Sn"), ("2803", "GC"), ("2817", "UN")];

/// A name template with its codes as names (`to_names`) or back as codes.
/// Unknown fields and options stay as they are.
fn template_text(template: &str, to_names: bool) -> String {
    let swap = |table: &[(&str, &str)], v: &str| -> String {
        table.iter().find(|(code, name)| if to_names { *code == v } else { *name == v }).map_or_else(|| v.to_string(), |(code, name)| if to_names { name.to_string() } else { code.to_string() })
    };
    let mut out = String::new();
    let mut rest = template;
    while let Some(i) = rest.find("<[") {
        out.push_str(&rest[..i + 2]);
        rest = &rest[i + 2..];
        let Some(j) = rest.find("]>") else { break };
        let field = &rest[..j];
        let (id, opts) = match field.find('(') {
            Some(k) if field.ends_with(')') => (&field[..k], Some(&field[k + 1..field.len() - 1])),
            _ => (field, None),
        };
        out.push_str(&swap(TEMPLATE_FIELDS, id));
        if let Some(opts) = opts {
            out.push('(');
            out.push_str(&opts.split('|').map(|o| swap(TEMPLATE_OPTIONS, o)).collect::<Vec<_>>().join("|"));
            out.push(')');
        }
        rest = &rest[j..];
    }
    out.push_str(rest);
    out
}

/// A component's name in its list (plan and model: segments then area
/// fill; section: segments; hatch lists: area fill).
fn component_name(list: usize, k: usize) -> &'static str {
    match (list, k) {
        (0 | 1, 0) | (3, _) => "Parcel Segments",
        _ => "Parcel Area Fill",
    }
}

fn color_text(c: Color) -> String {
    match c {
        Color::ByLayer => "ByLayer".into(),
        Color::ByBlock => "ByBlock".into(),
        c => match c.index() {
            Some(i @ 1..=7) => STYLE_COLORS[i as usize + 1].into(),
            Some(i) => i.to_string(),
            None => c.rgb().map_or_else(String::new, |(r, g, b)| format!("{r},{g},{b}")),
        },
    }
}

fn lineweight_text(w: i16) -> String {
    match w {
        -1 => "ByLayer".into(),
        -2 => "ByBlock".into(),
        w if w < 0 => "Default".into(),
        w => format!("{:.2} mm", f64::from(w) / 100.0),
    }
}

/// The drawing's layers and their colours (white where they have none).
fn layer_colors(doc: &document::CadDocument) -> Vec<(String, (u8, u8, u8))> {
    doc.layers.iter().map(|l| (l.name.clone(), l.color.rgb().or_else(|| l.color.index().and_then(|i| crate::ui::color_select::math::aci_rgb(i as u8))).unwrap_or((255, 255, 255)))).collect()
}

/// A parcel style's settings as Design, Section and Display show them.
fn style_design(doc: &document::CadDocument, style: Handle) -> Option<StyleDesign> {
    let st = c3d::parcel_style_settings(doc, style)?;
    // Measured: the list starts with "_No Markers" (the style record of that
    // name, or no record at all), the style's marker shown by name.
    let all = marker_styles(doc);
    let no_markers = all.iter().find(|m| m.0 == "_No Markers").map(|m| m.1);
    let markers: Vec<(String, u64)> = all.into_iter().filter(|m| m.0 != "_No Markers").collect();
    let none = crate::t!("No Markers").into_owned();
    let none_handle = match st.marker_style.value() {
        0 => 0,
        h if Some(h) == no_markers => h,
        _ => no_markers.unwrap_or(0),
    };
    let marker = markers.iter().find(|m| m.1 == st.marker_style.value()).map_or(none.clone(), |m| m.0.clone());
    let row = |list: usize| -> Vec<StyleRow> { st.lists.get(list).map_or_else(Vec::new, |l| l.iter().enumerate().map(|(k, (c, _))| style_row(doc, component_name(list, k), c)).collect()) };
    let hatch = |list: usize| -> Vec<StyleHatchRow> {
        st.lists.get(list).map_or_else(Vec::new, |l| {
            l.iter().filter_map(|(_, h)| h.as_ref()).map(|h| StyleHatchRow {
                component: "Parcel Area Fill".into(),
                // Type 0 is a user-defined single hatch: its pattern name is
                // not used and its Scale column shows the line spacing
                // (measured: the record's "ANSI31" shows as "user single";
                // a scale factor of 2.5 still shows 1.000, a spacing of 3.25
                // shows 3.250).
                pattern: if h.kind == 0 { crate::t!("user single").into_owned() } else { h.pattern.clone() },
                angle: with_units(doc, || crate::entities::common::format_angle(h.angle)),
                scale: format!("{:.3}", if h.kind == 0 { h.spacing } else { h.scale }),
            }).collect()
        })
    };
    let mut markers_shown: Vec<String> = vec![none];
    let mut marker_handles = vec![none_handle];
    let mut marker_looks = vec![None];
    for m in markers {
        markers_shown.push(m.0);
        marker_handles.push(m.1);
        marker_looks.push(marker_design(doc, Handle::new(m.1)).as_ref().and_then(crate::ui::window::parcel_preview::marker_look));
    }
    Some(StyleDesign {
        observe_fill: st.observe_fill,
        fill_distance: format!("{:.3}{}", st.fill_distance, distance_suffix(doc)),
        name_template: template_text(&st.name_template, true),
        marker,
        markers: markers_shown,
        view: 0,
        views: vec!["Plan", "Model", "Section"],
        rows: vec![row(0), row(1), row(3)],
        hatch: vec![hatch(4), hatch(5), Vec::new()],
        patterns: std::iter::once(crate::t!("user single").into_owned()).chain(crate::display::hatch_patterns::catalog().iter().map(|e| e.name.to_string())).collect(),
        shape: None,
        layers: doc.layers.iter().map(|l| l.name.clone()).collect(),
        linetypes: doc.line_types.iter().map(|l| l.name.clone()).collect(),
        marker_handles,
        no_markers: no_markers.unwrap_or(0),
        marker_menu: false,
        template_edit: None,
        layer_colors: layer_colors(doc),
        marker_looks,
        summary_closed: [false; 2],
        summary_row: None,
    })
}

/// A marker style's Marker and Display pages (see [`MarkerDesign`]).
fn marker_design(doc: &document::CadDocument, style: Handle) -> Option<StyleDesign> {
    let st = c3d::marker_style_settings(doc, style)?;
    let layer = |h: Handle| doc.layers.iter().find(|l| l.handle == h).map_or_else(|| "0".into(), |l| l.name.clone());
    let linetype = |h: Handle| doc.line_types.iter().find(|l| l.handle == h).map_or_else(|| "ByLayer".into(), |l| l.name.clone());
    let rows: Vec<Vec<StyleRow>> = st
        .lists
        .iter()
        .map(|l| {
            l.iter()
                .map(|c| StyleRow {
                    component: "Marker".into(),
                    visible: c.visible,
                    layer: layer(c.layer),
                    color: crate::t!(color_text(c.color).as_str()).into_owned(),
                    linetype: linetype(c.linetype),
                    scale: format!("{:.4}", c.linetype_scale),
                    lineweight: crate::t!(lineweight_text(c.lineweight).as_str()).into_owned(),
                })
                .collect()
        })
        .collect();
    let blocks = marker_blocks(doc);
    let m = st.marker;
    let block = blocks.iter().find(|b| b.1 == m.symbol).map(|b| b.0.clone()).unwrap_or_default();
    let shape = MarkerDesign {
        marker_type: m.marker_type,
        custom: (m.kind & 31) as u8,
        circle: m.kind & 32 != 0,
        square: m.kind & 64 != 0,
        block,
        blocks: blocks.into_iter().map(|b| b.0).collect(),
        size_type: usize::from(m.size_type.min(3)),
        size: marker_size_text(doc, m.size_type, m.size),
        fixed: m.fixed_scale.map(|v| format!("{v}")),
        rotation: format!("{:.4} (d)", m.rotation.to_degrees()),
        orientation: m.orientation,
        leader_stops: m.leader_stops,
        unit: match doc.header.insertion_units {
            6 => "m",
            2 => "'",
            _ => "",
        },
    };
    Some(StyleDesign {
        observe_fill: false,
        fill_distance: String::new(),
        name_template: String::new(),
        marker: String::new(),
        markers: Vec::new(),
        views: vec!["Plan", "Model", "Profile", "Section"],
        view: 0,
        hatch: vec![Vec::new(); rows.len()],
        patterns: Vec::new(),
        rows,
        shape: Some(shape),
        layers: doc.layers.iter().map(|l| l.name.clone()).collect(),
        linetypes: doc.line_types.iter().map(|l| l.name.clone()).collect(),
        marker_handles: Vec::new(),
        no_markers: 0,
        marker_menu: false,
        template_edit: None,
        layer_colors: layer_colors(doc),
        marker_looks: Vec::new(),
        summary_closed: [false; 2],
        summary_row: None,
    })
}

/// The blocks a marker style can draw (named, not layouts), by name.
fn marker_blocks(doc: &document::CadDocument) -> Vec<(String, Handle)> {
    let mut b: Vec<(String, Handle)> = doc.block_records.iter().filter(|r| !r.name.starts_with('*')).map(|r| (r.name.clone(), r.handle)).collect();
    b.sort_by_key(|x| x.0.to_lowercase());
    b
}

/// A marker size as the Marker page shows it (measured: "2.54mm" and
/// "2.50mm" for the drawing scale sizes 0.00254 and 0.0025 in a meter
/// drawing, "0.03" in absolute units).
fn marker_size_text(doc: &document::CadDocument, size_type: u8, size: f64) -> String {
    match (size_type, doc.header.insertion_units) {
        (0, 6) => format!("{:.2}mm", size * 1000.0),
        _ => trim_number(size),
    }
}

fn trim_number(v: f64) -> String {
    let s = format!("{v:.6}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// `st` with the Marker and Display pages' values.
fn apply_marker_design(doc: &document::CadDocument, mut st: c3d::MarkerStyleSettings, d: &StyleDesign) -> Result<c3d::MarkerStyleSettings, String> {
    let bad = || crate::t!("Enter a number.").into_owned();
    let number = |s: &str| s.trim().trim_end_matches("(d)").trim_end_matches("mm").trim().parse::<f64>().ok().filter(|v| v.is_finite());
    if let Some(m) = &d.shape {
        let size = number(&m.size).ok_or_else(bad)?;
        let mm = m.size.trim().ends_with("mm");
        st.marker.size = if mm { size / 1000.0 } else { size };
        if st.marker.size <= 0.0 {
            return Err(bad());
        }
        st.marker.rotation = number(&m.rotation).ok_or_else(bad)?.to_radians();
        st.marker.size_type = m.size_type as u8;
        st.marker.marker_type = m.marker_type;
        st.marker.kind = u32::from(m.custom) | if m.circle { 32 } else { 0 } | if m.square { 64 } else { 0 };
        for (k, f) in m.fixed.iter().enumerate() {
            st.marker.fixed_scale[k] = number(f).ok_or_else(bad)?;
        }
        st.marker.orientation = m.orientation;
        st.marker.leader_stops = m.leader_stops;
        st.marker.symbol = marker_blocks(doc).into_iter().find(|b| b.0 == m.block).map_or(Handle::new(0), |b| b.1);
    }
    for (rows, list) in d.rows.iter().zip(st.lists.iter_mut()) {
        for (r, c) in rows.iter().zip(list.iter_mut()) {
            c.visible = r.visible;
            if let Some(l) = doc.layers.iter().find(|l| l.name == r.layer) {
                c.layer = l.handle;
            }
            if let Some(l) = doc.line_types.iter().find(|l| l.name == r.linetype) {
                c.linetype = l.handle;
            }
            c.linetype_scale = number(&r.scale).filter(|v| *v > 0.0).ok_or_else(bad)?;
            if let Some(k) = STYLE_COLORS.iter().position(|n| crate::t!(*n) == r.color.as_str() || *n == r.color) {
                c.color = match k {
                    0 => Color::ByLayer,
                    1 => Color::ByBlock,
                    k => Color::from_index((k - 1) as i16),
                };
            }
            if let Some(k) = STYLE_LINEWEIGHTS.iter().position(|n| crate::t!(*n) == r.lineweight.as_str() || *n == r.lineweight) {
                c.lineweight = match k {
                    0 => -1,
                    1 => -2,
                    2 => -3,
                    k => (STYLE_LINEWEIGHTS[k].trim_end_matches(" mm").parse::<f64>().unwrap_or(0.0) * 100.0).round() as i16,
                };
            }
        }
    }
    Ok(st)
}

/// The drawing's marker styles (named ones), by name and record.
/// The drawing's marker styles: those of the collection most of them share,
/// sorted by name as the style lists are.
fn marker_styles(doc: &document::CadDocument) -> Vec<(String, u64)> {
    let all: Vec<(String, Handle, Handle)> = doc
        .objects
        .iter()
        .filter_map(|(h, o)| match o {
            document::objects::ObjectType::Civil(a) if a.dxf_name == "AECC_ROADWAYMARKER_STYLE" => a.decode().strings.first().filter(|n| !n.is_empty()).map(|n| (n.clone(), *h, a.owner)),
            _ => None,
        })
        .collect();
    let owner = all.iter().map(|m| m.2).max_by_key(|o| all.iter().filter(|m| m.2 == *o).count());
    // Records named by a GUID are kept for other styles' use and not listed
    // (measured).
    let guid = |n: &str| n.len() == 36 && n.char_indices().all(|(k, c)| if [8, 13, 18, 23].contains(&k) { c == '-' } else { c.is_ascii_hexdigit() });
    let named: Vec<(String, Handle)> = all.into_iter().filter(|m| Some(m.2) == owner && !guid(&m.0)).map(|m| (m.0, m.1)).collect();
    sorted(&named)
}

/// The unit mark a distance of the style window carries (measured: "5.000m"
/// in a meter drawing; feet `'`).
fn distance_suffix(doc: &document::CadDocument) -> &'static str {
    match doc.header.insertion_units {
        6 => "m",
        2 => "'",
        _ => "",
    }
}

/// `f` with the units of `doc` (angles and lengths written as it writes them).
fn with_units<T>(doc: &document::CadDocument, f: impl FnOnce() -> T) -> T {
    use crate::entities::common::{set_unit_context, unit_context, UnitContext};
    let saved = unit_context();
    set_unit_context(UnitContext::from_header(&doc.header));
    let out = f();
    set_unit_context(saved);
    out
}

/// The design's typed values in the form the drawing writes them (fill
/// distance with three places and its unit, hatch angles in the drawing's
/// angle format, scales and the marker's size and rotation as the pages
/// first show them); a value that does not read is left as typed.
fn normalize_design(doc: &document::CadDocument, d: &mut StyleDesign) {
    let number = |s: &str| s.trim().trim_end_matches("(d)").trim().trim_end_matches(['m', '\'']).trim().parse::<f64>().ok().filter(|v| v.is_finite());
    if d.shape.is_none() {
        if let Some(v) = number(&d.fill_distance).filter(|v| *v >= 0.0) {
            d.fill_distance = format!("{v:.3}{}", distance_suffix(doc));
        }
    }
    for h in d.hatch.iter_mut().flatten() {
        if let Some(a) = with_units(doc, || crate::entities::common::parse_angle(&h.angle)).filter(|a| a.is_finite()) {
            h.angle = with_units(doc, || crate::entities::common::format_angle(a));
        }
        if let Some(v) = h.scale.trim().parse::<f64>().ok().filter(|v| v.is_finite() && *v > 0.0) {
            h.scale = format!("{v:.3}");
        }
    }
    for r in d.rows.iter_mut().flatten() {
        if let Some(v) = r.scale.trim().parse::<f64>().ok().filter(|v| v.is_finite() && *v > 0.0) {
            r.scale = format!("{v:.4}");
        }
    }
    if let Some(m) = d.shape.as_mut() {
        if let Some(v) = number(&m.rotation) {
            m.rotation = format!("{v:.4} (d)");
        }
        let mm = m.size.trim().ends_with("mm");
        if let Some(v) = m.size.trim().trim_end_matches("mm").trim().parse::<f64>().ok().filter(|v| v.is_finite() && *v > 0.0) {
            m.size = marker_size_text(doc, m.size_type as u8, if mm { v / 1000.0 } else { v });
        }
    }
}

/// `st` with the window's Design, Section and Display values.
/// A style component as a Display row shows it.
pub(in crate::app::commands) fn style_row(doc: &document::CadDocument, component: &str, c: &c3d::ParcelStyleComponent) -> StyleRow {
    StyleRow {
        component: component.into(),
        visible: c.visible,
        layer: doc.layers.iter().find(|l| l.handle == c.layer).map_or_else(|| "0".into(), |l| l.name.clone()),
        color: crate::t!(color_text(c.color).as_str()).into_owned(),
        linetype: doc.line_types.iter().find(|l| l.handle == c.linetype).map_or_else(|| "ByLayer".into(), |l| l.name.clone()),
        scale: format!("{:.4}", c.linetype_scale),
        lineweight: crate::t!(lineweight_text(c.lineweight).as_str()).into_owned(),
    }
}

/// A Display row written back to its component.
pub(in crate::app::commands) fn apply_row(doc: &document::CadDocument, r: &StyleRow, c: &mut c3d::ParcelStyleComponent) -> Result<(), String> {
    c.visible = r.visible;
    if let Some(l) = doc.layers.iter().find(|l| l.name == r.layer) {
        c.layer = l.handle;
    }
    if let Some(l) = doc.line_types.iter().find(|l| l.name == r.linetype) {
        c.linetype = l.handle;
    }
    c.linetype_scale = r.scale.trim().parse::<f64>().ok().filter(|v| v.is_finite() && *v > 0.0).ok_or_else(|| crate::t!("Enter a number.").into_owned())?;
    if let Some(k) = STYLE_COLORS.iter().position(|n| crate::t!(*n) == r.color.as_str() || *n == r.color) {
        c.color = match k {
            0 => Color::ByLayer,
            1 => Color::ByBlock,
            k => Color::from_index((k - 1) as i16),
        };
    }
    if let Some(k) = STYLE_LINEWEIGHTS.iter().position(|n| crate::t!(*n) == r.lineweight.as_str() || *n == r.lineweight) {
        c.lineweight = match k {
            0 => -1,
            1 => -2,
            2 => -3,
            k => (STYLE_LINEWEIGHTS[k].trim_end_matches(" mm").parse::<f64>().unwrap_or(0.0) * 100.0).round() as i16,
        };
    }
    Ok(())
}

fn apply_design(doc: &document::CadDocument, mut st: c3d::ParcelStyleSettings, d: &StyleDesign) -> Result<c3d::ParcelStyleSettings, String> {
    st.observe_fill = d.observe_fill;
    st.fill_distance = d.fill_distance.trim().trim_end_matches(['m', '\'']).trim().parse::<f64>().ok().filter(|v| v.is_finite() && *v >= 0.0).ok_or_else(|| crate::t!("Enter a number.").into_owned())?;
    st.name_template = template_text(&d.name_template, false);
    st.marker_style = Handle::new(d.markers.iter().position(|m| *m == d.marker).and_then(|k| d.marker_handles.get(k).copied()).unwrap_or(0));
    for (view, list) in [(0, 0), (1, 1), (2, 3)] {
        for (r, (c, _)) in d.rows[view].iter().zip(st.lists[list].iter_mut()) {
            apply_row(doc, r, c)?;
        }
    }
    // A predefined pattern's Scale column is its scale factor, a
    // user-defined one's its line spacing (measured: ANSI37 at 2.5 shows
    // 2.500; a user-defined hatch shows its spacing 3.250).
    for (view, list) in [(0, 4), (1, 5)] {
        let rows = d.hatch.get(view).map_or(&[][..], |r| r.as_slice());
        for (r, h) in rows.iter().zip(st.lists[list].iter_mut().filter_map(|(_, h)| h.as_mut())) {
            // "user single" makes the row a user-defined single hatch; any
            // other name a predefined pattern.
            if r.pattern == crate::t!("user single") || r.pattern == "user single" {
                h.kind = 0;
            } else if let Some(e) = crate::display::hatch_patterns::find(&r.pattern) {
                h.kind = 1;
                h.pattern = e.name.to_string();
            }
            h.angle = with_units(doc, || crate::entities::common::parse_angle(&r.angle)).filter(|a| a.is_finite()).ok_or_else(|| crate::t!("Enter an angle.").into_owned())?;
            let v = r.scale.trim().parse::<f64>().ok().filter(|v| v.is_finite() && *v > 0.0).ok_or_else(|| crate::t!("Enter a number.").into_owned())?;
            if h.kind == 0 {
                h.spacing = v;
            } else {
                h.scale = v;
            }
        }
    }
    Ok(st)
}

impl OpenCADStudio {
    fn style_list(&self, list: StyleList) -> (Vec<(String, u64)>, usize) {
        let Some(w) = self.dialogs.parcel_dialogs.create.as_ref() else { return (Vec::new(), 0) };
        match list {
            StyleList::Parcel => (w.styles.clone(), w.style),
            StyleList::Area => (w.area_labels.clone(), w.area_label),
            StyleList::Line => (w.line_labels.clone(), w.line_label),
            StyleList::Curve => (w.curve_labels.clone(), w.curve_label),
            // The marker styles after "_No Markers", which is picked while
            // the style has none (measured).
            StyleList::Marker => match w.style_edit.as_ref().and_then(|e| e.design.as_ref()) {
                Some(d) => (
                    d.markers.iter().cloned().zip(d.marker_handles.iter().enumerate().map(|(k, h)| if k == 0 && *h == 0 { d.no_markers } else { *h })).collect(),
                    d.markers.iter().position(|m| *m == d.marker).unwrap_or(0),
                ),
                None => (Vec::new(), 0),
            },
        }
    }

    /// The create window's style lists read again, `select` picked in
    /// `list`.
    fn refresh_style_lists(&mut self, list: StyleList, select: Handle) {
        let i = self.active_tab;
        let Some(w) = self.dialogs.parcel_dialogs.create.as_mut() else { return };
        let command = match w.form {
            ParcelForm::Objects => "AeccCreateParcelFromObjects",
            ParcelForm::Layout => "AeccCreateParcelByLayout",
        };
        let choices = c3d::parcel_style_choices(&self.tabs[i].scene.session.document, command);
        let keep = |old: &[(String, u64)], k: usize, new: &[(String, u64)]| old.get(k).and_then(|o| new.iter().position(|n| n.1 == o.1)).unwrap_or(0);
        let styles = sorted(&choices.parcel_styles);
        let area = sorted(&choices.area_label_styles);
        let line = sorted(&choices.line_label_styles);
        let curve = sorted(&choices.curve_label_styles);
        w.style = keep(&w.styles, w.style, &styles);
        w.area_label = keep(&w.area_labels, w.area_label, &area);
        w.line_label = keep(&w.line_labels, w.line_label, &line);
        w.curve_label = keep(&w.curve_labels, w.curve_label, &curve);
        let pick = |l: &[(String, u64)]| l.iter().position(|s| s.1 == select.value());
        match list {
            StyleList::Parcel => w.style = pick(&styles).unwrap_or(w.style),
            StyleList::Area => w.area_label = pick(&area).unwrap_or(w.area_label),
            StyleList::Line => w.line_label = pick(&line).unwrap_or(w.line_label),
            StyleList::Curve => w.curve_label = pick(&curve).unwrap_or(w.curve_label),
            StyleList::Marker => {}
        }
        (w.styles, w.area_labels, w.line_labels, w.curve_labels) = (styles, area, line, curve);
        self.dialogs.parcel_dialogs.choices = choices;
    }

    /// The Design, Section and Display settings of the parcel style window.
    pub(super) fn parcel_style_design(&mut self) -> Option<&mut StyleDesign> {
        self.dialogs.parcel_dialogs.create.as_mut()?.style_edit.as_mut()?.design.as_mut()
    }

    /// A style button's menu item.
    pub(super) fn parcel_style_action(&mut self, list: StyleList, action: StyleAction) -> Task<Message> {
        let i = self.active_tab;
        if let Some(w) = self.dialogs.parcel_dialogs.create.as_mut() {
            w.style_menu = None;
        }
        let (names, k) = self.style_list(list);
        let Some(&(ref current, source)) = names.get(k) else {
            // Every action starts from a style of the list (a new one is
            // made in its collection), so an empty list says why nothing
            // happens instead (#4921).
            if let Some(w) = self.dialogs.parcel_dialogs.create.as_mut() {
                w.error = Some(crate::t!("The drawing has no styles in this list yet. Start the drawing from a template that has Civil styles.").into_owned());
            }
            return Task::none();
        };
        let doc = &self.tabs[i].scene.session.document;
        // A name no style of the list has: the one given, then "(n)" after it.
        let free = |base: String| std::iter::once(base.clone()).chain((2..).map(|n| format!("{base} ({n})"))).find(|n| !names.iter().any(|s| s.0.eq_ignore_ascii_case(n))).unwrap_or(base);
        // Measured: a copy is "<name> [Copy]", then "<name> [Copy 1]", ...
        let copy_name = |current: &str| std::iter::once(format!("{current} [Copy]")).chain((1..).map(|n| format!("{current} [Copy {n}]"))).find(|n| !names.iter().any(|s| s.0.eq_ignore_ascii_case(n))).unwrap_or_default();
        let now = local_stamp(Some(now_secs()));
        let edit = match (list, action) {
            // A marker style's own window (its Information): Copy shows the
            // source's like a parcel style copy does, Edit the style's.
            (StyleList::Marker, StyleAction::New) => {
                // The settings a new style starts from, read off a scratch
                // copy of the drawing.
                let mut scratch = doc.clone();
                let design = c3d::add_new_marker_style(&mut scratch, Handle::new(source), "\u{1}", &user_name(), now_secs()).ok().and_then(|h| marker_design(&scratch, h));
                let name = free(crate::t!("New Marker Style").into_owned());
                if let Some(w) = self.dialogs.parcel_dialogs.create.as_mut() {
                    w.marker_edit = Some(StyleEditWindow { source, editing: false, name: name.clone(), description: Multiline::default(), created_by: user_name(), created: now.clone(), modified_by: user_name(), modified: now, error: None, tab: 0, title: name, design });
                }
                return Task::none();
            }
            (StyleList::Marker, StyleAction::Copy | StyleAction::Edit) => {
                let editing = action == StyleAction::Edit;
                if let Some(info) = c3d::parcel_style_info(doc, Handle::new(source)) {
                    let window = StyleEditWindow {
                        source,
                        editing,
                        name: if editing { info.name.clone() } else { copy_name(current) },
                        description: Multiline::new(&info.description),
                        created_by: info.created_by,
                        created: if editing { local_stamp(info.created) } else { now.clone() },
                        modified_by: info.modified_by,
                        modified: if editing { local_stamp(info.modified) } else { now },
                        error: None,
                        tab: 0,
                        title: String::new(),
                        design: marker_design(doc, Handle::new(source)),
                    };
                    if let Some(w) = self.dialogs.parcel_dialogs.create.as_mut() {
                        w.marker_edit = Some(StyleEditWindow { title: window.name.clone(), ..window });
                    }
                }
                return Task::none();
            }
            (StyleList::Marker, _) => None,
            (_, StyleAction::Pick) => return self.on_parcel_dialog(M::PickStyle),
            // Measured: Create New starts "New Parcel Style", made by the
            // user, without a description.
            (StyleList::Parcel, StyleAction::New) => {
                let default = self.dialogs.parcel_dialogs.choices.parcel_style.map_or(source, |h| h.value());
                {
                    // The settings a new style starts from, read off a
                    // scratch copy of the drawing.
                    let mut scratch = doc.clone();
                    let design = c3d::add_new_parcel_style(&mut scratch, Handle::new(default), "\u{1}", &user_name(), now_secs()).ok().and_then(|h| style_design(&scratch, h));
                    Some(StyleEditWindow { source: default, editing: false, name: free(crate::t!("New Parcel Style").into_owned()), description: Multiline::default(), created_by: user_name(), created: now.clone(), modified_by: user_name(), modified: now, error: None, tab: 0, title: String::new(), design })
                }
            }
            // Measured: Copy Current Selection names the copy "<name> [Copy]"
            // and keeps the description and the creator.
            (StyleList::Parcel, StyleAction::Copy) => {
                let info = c3d::parcel_style_info(doc, Handle::new(source));
                Some(StyleEditWindow {
                    source,
                    editing: false,
                    name: copy_name(current),
                    description: Multiline::new(&info.as_ref().map(|i| i.description.clone()).unwrap_or_default()),
                    created_by: info.as_ref().map(|i| i.created_by.clone()).unwrap_or_default(),
                    created: now.clone(),
                    // Measured: the window shows the source's last modifier;
                    // the copy is written with the user's.
                    modified_by: info.map(|i| i.modified_by).unwrap_or_default(),
                    modified: now,
                    error: None,
                    tab: 0,
                    title: String::new(),
                    design: style_design(doc, Handle::new(source)),
                })
            }
            (StyleList::Parcel, StyleAction::Edit) => c3d::parcel_style_info(doc, Handle::new(source)).map(|info| StyleEditWindow {
                source,
                editing: true,
                name: info.name,
                description: Multiline::new(&info.description),
                created_by: info.created_by,
                created: local_stamp(info.created),
                modified_by: info.modified_by,
                modified: local_stamp(info.modified),
                error: None,
                tab: 0,
                title: String::new(),
                design: style_design(doc, Handle::new(source)),
            }),
            // A label style copies straight away (its editor is the label
            // style composer).
            (_, StyleAction::Copy) => {
                let name = free(format!("{current} [Copy]"));
                self.push_undo_snapshot(i, "CREATEPARCELFROMOBJECTS");
                match c3d::add_label_style(&mut self.tabs[i].scene.session.document, Handle::new(source), &name, |_| {}) {
                    Ok(h) => {
                        self.tabs[i].dirty = true;
                        self.refresh_style_lists(list, h);
                    }
                    Err(e) => {
                        if let Some(w) = self.dialogs.parcel_dialogs.create.as_mut() {
                            w.error = Some(e.to_string());
                        }
                    }
                }
                None
            }
            _ => None,
        };
        if let (Some(w), Some(mut edit)) = (self.dialogs.parcel_dialogs.create.as_mut(), edit) {
            // Measured: the title keeps the name the window opened with
            // (typing a name or Apply does not change it).
            edit.title = edit.name.clone();
            w.style_edit = Some(edit);
        }
        Task::none()
    }

    /// Style Detail of a list: each style's Information.
    pub(super) fn parcel_style_detail(&mut self, list: StyleList) {
        let i = self.active_tab;
        let (names, k) = self.style_list(list);
        let doc = &self.tabs[i].scene.session.document;
        let infos = names
            .iter()
            .map(|n| match c3d::parcel_style_info(doc, Handle::new(n.1)) {
                Some(info) => [info.description, info.created_by, local_stamp(info.created), info.modified_by, local_stamp(info.modified)],
                None => Default::default(),
            })
            .collect();
        // Each style's settings, for its preview.
        let previews = names
            .iter()
            .map(|n| match list {
                StyleList::Parcel => style_design(doc, Handle::new(n.1)),
                StyleList::Marker => marker_design(doc, Handle::new(n.1)),
                _ => None,
            })
            .collect();
        if let Some(w) = self.dialogs.parcel_dialogs.create.as_mut() {
            w.style_menu = None;
            let current = if k < names.len() { k } else { 0 };
            if let Some(d) = w.style_edit.as_mut().and_then(|e| e.design.as_mut()) {
                d.marker_menu = false;
            }
            w.style_detail = Some(StyleDetailWindow { list, names: names.into_iter().map(|n| n.0).collect(), infos, current, previews, tab: 0 });
        }
    }

    /// The parcel style window's OK: the style is written (a new one added
    /// to the drawing at once, as the application adds it) and picked.
    pub(super) fn parcel_style_edit_ok(&mut self, close: bool) {
        let i = self.active_tab;
        let Some(e) = self.dialogs.parcel_dialogs.create.as_ref().and_then(|w| w.style_edit.clone()) else { return };
        let name = e.name.trim().to_string();
        let (names, _) = self.style_list(StyleList::Parcel);
        let error = if name.is_empty() {
            Some(crate::t!("The name must be at least one character long.").into_owned())
        } else if names.iter().any(|s| s.0.eq_ignore_ascii_case(&name) && !(e.editing && s.1 == e.source)) {
            Some(crate::tf!("The name, {}, is already in use.", name).into_owned())
        } else {
            None
        };
        // The design's values are checked before anything is written, so a
        // bad value leaves the drawing as it was.
        let error = error.or_else(|| {
            let doc = &self.tabs.get(i)?.scene.session.document;
            let d = e.design.as_ref()?;
            let st = c3d::parcel_style_settings(doc, Handle::new(e.source))?;
            apply_design(doc, st, d).err()
        });
        if let Some(error) = error {
            if let Some(edit) = self.dialogs.parcel_dialogs.create.as_mut().and_then(|w| w.style_edit.as_mut()) {
                edit.error = Some(error);
            }
            return;
        }
        self.push_undo_snapshot(i, "CREATEPARCELFROMOBJECTS");
        let doc = &mut self.tabs[i].scene.session.document;
        let result = if e.editing {
            c3d::set_parcel_style_info(doc, Handle::new(e.source), &name, &e.description.text(), &user_name(), now_secs()).map(|_| Handle::new(e.source))
        } else if e.design.is_some() && e.created_by == user_name() && e.description.text().is_empty() && e.modified_by == user_name() {
            // Create New (made by the user): the new style's own settings.
            c3d::add_new_parcel_style(doc, Handle::new(e.source), &name, &user_name(), now_secs())
        } else {
            c3d::add_parcel_style(doc, Handle::new(e.source), &name, &e.description.text(), &e.created_by, &user_name(), now_secs())
        };
        let result = result.and_then(|h| match &e.design {
            Some(d) => {
                let st = c3d::parcel_style_settings(doc, h).ok_or_else(|| document::error::DxfError::Parse("parcel style settings cannot be read".into()))?;
                match apply_design(doc, st, d) {
                    Ok(st) => c3d::set_parcel_style_settings(doc, h, &st, &user_name(), now_secs()).map(|_| h),
                    Err(m) => Err(document::error::DxfError::Parse(m)),
                }
            }
            None => Ok(h),
        });
        match result {
            Ok(h) => {
                self.tabs[i].dirty = true;
                self.finish_parcel_edit(i, &[]);
                if let Some(w) = self.dialogs.parcel_dialogs.create.as_mut() {
                    if close {
                        w.style_edit = None;
                    } else if let Some(edit) = w.style_edit.as_mut() {
                        // Apply: the window stays on the style written, now
                        // edited in place.
                        edit.source = h.value();
                        edit.editing = true;
                        edit.name = name.clone();
                    }
                }
                self.refresh_style_lists(StyleList::Parcel, h);
            }
            Err(err) => {
                if let Some(edit) = self.dialogs.parcel_dialogs.create.as_mut().and_then(|w| w.style_edit.as_mut()) {
                    edit.error = Some(err.to_string());
                }
            }
        }
    }

    /// OK/Apply of the marker style window: a copy of the source written
    /// with the name and description, or the style's Information.
    pub(super) fn marker_style_edit_ok(&mut self, close: bool) {
        let i = self.active_tab;
        let Some(e) = self.dialogs.parcel_dialogs.create.as_ref().and_then(|w| w.marker_edit.clone()) else { return };
        let name = e.name.trim().to_string();
        let (names, _) = self.style_list(StyleList::Marker);
        let error = if name.is_empty() {
            Some(crate::t!("The name must be at least one character long.").into_owned())
        } else if names.iter().any(|s| s.0.eq_ignore_ascii_case(&name) && !(e.editing && s.1 == e.source)) {
            Some(crate::tf!("The name, {}, is already in use.", name).into_owned())
        } else {
            None
        };
        let set_error = |this: &mut Self, m: String| {
            if let Some(edit) = this.dialogs.parcel_dialogs.create.as_mut().and_then(|w| w.marker_edit.as_mut()) {
                edit.error = Some(m);
            }
        };
        if let Some(m) = error {
            return set_error(self, m);
        }
        self.push_undo_snapshot(i, "CREATEPARCELFROMOBJECTS");
        let doc = &mut self.tabs[i].scene.session.document;
        let result = if e.editing {
            c3d::set_parcel_style_info(doc, Handle::new(e.source), &name, &e.description.text(), &user_name(), now_secs()).map(|_| Handle::new(e.source))
        } else {
            c3d::add_parcel_style(doc, Handle::new(e.source), &name, &e.description.text(), &e.created_by, &user_name(), now_secs())
        };
        let result = result.and_then(|h| match &e.design {
            Some(d) => {
                let st = c3d::marker_style_settings(doc, h).ok_or_else(|| document::error::DxfError::Parse("marker style settings cannot be read".into()))?;
                match apply_marker_design(doc, st, d) {
                    Ok(st) => c3d::set_marker_style_settings(doc, h, &st, &user_name(), now_secs()).map(|_| h),
                    Err(m) => Err(document::error::DxfError::Parse(m)),
                }
            }
            None => Ok(h),
        });
        match result {
            Ok(h) => {
                self.tabs[i].dirty = true;
                self.finish_parcel_edit(i, &[]);
                // The parcel style window lists the marker styles again with
                // the one written picked.
                let doc = &self.tabs[i].scene.session.document;
                let fresh = self.dialogs.parcel_dialogs.create.as_ref().and_then(|w| w.style_edit.as_ref()).and_then(|e| style_design(doc, Handle::new(e.source)));
                if let Some(w) = self.dialogs.parcel_dialogs.create.as_mut() {
                    if let (Some(d), Some(f)) = (w.style_edit.as_mut().and_then(|e| e.design.as_mut()), fresh) {
                        d.markers = f.markers;
                        d.marker_handles = f.marker_handles;
                        if let Some(k) = d.marker_handles.iter().position(|m| *m == h.value()) {
                            d.marker = d.markers[k].clone();
                        }
                    }
                    if close {
                        w.marker_edit = None;
                    } else if let Some(edit) = w.marker_edit.as_mut() {
                        edit.source = h.value();
                        edit.editing = true;
                        edit.name = name;
                    }
                }
            }
            Err(err) => set_error(self, err.to_string()),
        }
    }

    /// OK in the style list window: its style becomes the one of its field.
    pub(super) fn close_parcel_style_detail(&mut self) {
        if let Some(w) = self.dialogs.parcel_dialogs.create.as_mut() {
            if let Some(d) = w.style_detail.take() {
                let k = d.current;
                match d.list {
                    StyleList::Parcel => w.style = k,
                    StyleList::Area => w.area_label = k,
                    StyleList::Line => w.line_label = k,
                    StyleList::Curve => w.curve_label = k,
                    StyleList::Marker => {
                        if let Some(design) = w.style_edit.as_mut().and_then(|e| e.design.as_mut()) {
                            if let Some(name) = d.names.get(k) {
                                design.marker = name.clone();
                            }
                        }
                    }
                }
            }
        }
    }

    /// A field of the Marker page.
    pub(super) fn parcel_marker_field(&mut self, e: crate::ui::window::parcel_dialogs::MarkerEdit) {
        use crate::ui::window::parcel_dialogs::MarkerEdit as E;
        if let Some(m) = self.dialogs.parcel_dialogs.create.as_mut().and_then(|w| w.marker_edit.as_mut()).and_then(|e| e.design.as_mut()).and_then(|d| d.shape.as_mut()) {
            match e {
                E::Type(v) => m.marker_type = v,
                E::Custom(v) => m.custom = v,
                E::Circle(b) => m.circle = b,
                E::Square(b) => m.square = b,
                E::Block(v) => m.block = v,
                E::SizeType(v) => m.size_type = v,
                E::Size(v) => m.size = v,
                E::Fixed(k, v) => {
                    if let Some(f) = m.fixed.get_mut(k) {
                        *f = v;
                    }
                }
                E::Rotation(v) => m.rotation = v,
                E::Orientation(v) => m.orientation = v,
                E::LeaderStops(v) => m.leader_stops = v,
            }
        }
        if let Some(e) = self.dialogs.parcel_dialogs.create.as_mut().and_then(|w| w.marker_edit.as_mut()) {
            e.error = None;
        }
    }

    /// A page or a field of the style being edited.
    pub(super) fn parcel_style_field(&mut self, message: M) {
        if let Some(e) = self.dialogs.parcel_dialogs.create.as_mut().and_then(|w| w.marker_edit.as_mut().or(w.style_edit.as_mut())) {
            e.error = None;
            if let M::StyleTab(t) = message {
                // Leaving a page, what was typed shows as the
                // drawing writes it (the Summary reads these).
                if let (Some(d), Some(tab)) = (e.design.as_mut(), self.tabs.get(self.active_tab)) {
                    normalize_design(&tab.scene.session.document, d);
                }
                e.tab = t;
            } else if let Some(d) = e.design.as_mut() {
                let view = d.view.min(d.rows.len().saturating_sub(1));
                match message {
                    M::StyleObserve(b) => d.observe_fill = b,
                    M::StyleFillDistance(v) => d.fill_distance = v,
                    M::StyleTemplate(v) => d.name_template = v,
                    M::StyleMarker(v) => d.marker = v,
                    M::StyleView(v) => d.view = v,
                    M::StyleVisible(k, b) => {
                        if let Some(r) = d.rows[view].get_mut(k) {
                            r.visible = b;
                        }
                    }
                    M::StyleHatch(k, f, v) => {
                        if let Some(h) = d.hatch.get_mut(view).and_then(|h| h.get_mut(k)) {
                            match f {
                                HatchField::Pattern => h.pattern = v,
                                HatchField::Angle => h.angle = v,
                                HatchField::Scale => h.scale = v,
                            }
                        }
                    }
                    M::StyleRowField(k, f, v) => {
                        if let Some(r) = d.rows[view].get_mut(k) {
                            match f {
                                StyleField::Layer => r.layer = v,
                                StyleField::Color => r.color = v,
                                StyleField::Linetype => r.linetype = v,
                                StyleField::Scale => r.scale = v,
                                StyleField::Lineweight => r.lineweight = v,
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    /// The Summary page of a style: its groups and the row picked.
    pub(super) fn parcel_style_summary(&mut self, message: M) {
        if let Some(d) = self.dialogs.parcel_dialogs.create.as_mut().and_then(|w| w.marker_edit.as_mut().or(w.style_edit.as_mut())).and_then(|e| e.design.as_mut()) {
            match message {
                M::StyleSummaryGroup(g, open) => {
                    if let Some(c) = d.summary_closed.get_mut(g) {
                        *c = !open;
                    }
                }
                M::StyleSummaryAll(open) => d.summary_closed = [!open; 2],
                M::StyleSummaryRow(k) => d.summary_row = Some(k),
                _ => {}
            }
        }
    }

    /// The name template window of a parcel style.
    pub(super) fn parcel_style_template(&mut self, message: &M) {
        if let Some(d) = self.parcel_style_design() {
            match (message, d.template_edit.as_mut()) {
                (M::StyleTemplateText(v), Some(t)) => t.0 = Multiline::new(v),
                // One line: Enter adds nothing.
                (M::StyleTemplateTextEdit(iced::widget::text_editor::Action::Edit(iced::widget::text_editor::Edit::Enter)), Some(_)) => {}
                (M::StyleTemplateTextEdit(a), Some(t)) => t.0.0.perform(a.clone()),
                (M::StyleTemplateField(k), Some(t)) => t.1 = *k,
                (M::StyleTemplateAdd(k), Some(t)) => {
                    t.1 = *k;
                    let field = crate::ui::window::parcel_dialogs::TEMPLATE_FIELDS.get(t.1).copied().unwrap_or("Parcel Number");
                    t.0.0.perform(iced::widget::text_editor::Action::Edit(iced::widget::text_editor::Edit::Paste(std::sync::Arc::new(format!("<[{field}]>")))));
                }
                // Measured: Insert puts `<[field]>` at the cursor, in place
                // of the selection.
                (M::StyleTemplateInsert, Some(t)) => {
                    let field = crate::ui::window::parcel_dialogs::TEMPLATE_FIELDS.get(t.1).copied().unwrap_or("Parcel Number");
                    t.0.0.perform(iced::widget::text_editor::Action::Edit(iced::widget::text_editor::Edit::Paste(std::sync::Arc::new(format!("<[{field}]>")))));
                }
                (M::StyleTemplateOk, Some(_)) => {
                    if let Some((text, _)) = d.template_edit.take() {
                        d.name_template = text.text().replace(['\r', '\n'], "");
                    }
                }
                _ => d.template_edit = None,
            }
        }
    }
}

#[cfg(test)]
mod template_text_tests {
    #[test]
    fn codes_and_names_round_trip() {
        let codes = "<[167804933(2449)]> : <[16809985(2593|2803|2817)]>";
        let names = "<[Parcel Style Name(CP)]> : <[Parcel Number(Sn|GC|UN)]>";
        assert_eq!(super::template_text(codes, true), names);
        assert_eq!(super::template_text(names, false), codes);
        assert_eq!(super::template_text("Lot <[16809985]>", true), "Lot <[Parcel Number]>");
    }
}
