//! The rows the Properties palette shows for these objects.

use super::*;

/// The Properties field of a COGO point's name, which the codec's point database keeps.
pub const COGO_POINT_NAME: &str = "ext_civil_point_name";

/// The Properties field of a pipe network part's name, which the part's record pins to a slot.
pub const NETWORK_PART_NAME: &str = "ext_civil_part_name";

/// The Properties field of a pipe's slope: its fall from start to end over
/// its plan length, in percent (the codec's `PipeSlope::Fall`).
pub const PIPE_SLOPE: &str = "ext_civil_pipe_slope";

/// The Properties field of a pipe's part size, a choice among its family's
/// catalog sizes.
pub const PIPE_PART_SIZE: &str = "ext_civil_pipe_part_size";

/// A structure's catalog size fields as Properties rows: the field code, the
/// row's field id and its label (the catalog's sizes are in inches).
pub const STRUCTURE_SIZE_FIELDS: [(&str, &str, &str); 18] = [
    ("SID", "ext_civil_structure_size_sid", "Inner Structure Diameter (in)"),
    ("SIW", "ext_civil_structure_size_siw", "Inner Structure Width (in)"),
    ("SIL", "ext_civil_structure_size_sil", "Inner Structure Length (in)"),
    ("SRS", "ext_civil_structure_size_srs", "Rim to Sump Height (in)"),
    ("SBH", "ext_civil_structure_size_sbh", "Barrel Height (in)"),
    ("SCH", "ext_civil_structure_size_sch", "Cone Height (in)"),
    ("WTh", "ext_civil_structure_size_wth", "Wall Thickness (in)"),
    ("FTh", "ext_civil_structure_size_fth", "Floor Thickness (in)"),
    ("SSTh", "ext_civil_structure_size_ssth", "Slab Thickness (in)"),
    ("SFD", "ext_civil_structure_size_sfd", "Frame Diameter (in)"),
    ("SFH", "ext_civil_structure_size_sfh", "Frame Height (in)"),
    ("SFL", "ext_civil_structure_size_sfl", "Frame Length (in)"),
    ("SFW", "ext_civil_structure_size_sfw", "Frame Width (in)"),
    ("SBSH", "ext_civil_structure_size_sbsh", "Bounding Shape Height (in)"),
    ("SBSL", "ext_civil_structure_size_sbsl", "Bounding Shape Length (in)"),
    ("SBSW", "ext_civil_structure_size_sbsw", "Bounding Shape Width (in)"),
    ("SHBTh", "ext_civil_structure_size_shbth", "Headwall Base Thickness (in)"),
    ("SHBW", "ext_civil_structure_size_shbw", "Headwall Base Width (in)"),
];

/// A structure's catalog family (its record's family text) and the current
/// values of the family's size fields, by code, from its part definition.
pub fn structure_part_size(data: &ToolsetEntity, document: &document::Document) -> Option<(String, Vec<(&'static str, f64)>)> {
    if data.dxf_name != "AECC_STRUCTURE" {
        return None;
    }
    let family = data.decode().strings.get(2)?.clone();
    let choices = c3d::network_structure_size_fields(&family);
    if choices.is_empty() {
        return None;
    }
    let fields = object_arch(document, data.pipe_part_definition()?)?.network_part_fields();
    let values = choices
        .iter()
        .filter_map(|(code, _)| Some((*code, fields.iter().find(|f| f.code == *code && f.unit != "mm")?.value)))
        .collect();
    Some((family, values))
}

/// The catalog family and size name of a pipe network part: its part
/// definition's `PrtSN` text, and the pipe family whose sizes list it.
pub fn pipe_part_size(data: &ToolsetEntity, document: &document::Document) -> Option<(&'static str, String)> {
    let strings = object_arch(document, data.pipe_part_definition()?)?.decode().strings;
    let size = (0..strings.len().saturating_sub(6))
        .find(|&i| strings[i] == "AeccNetworkPartDataField" && strings[i + 2] == "PrtSN")
        .map(|i| strings[i + 6].clone())?;
    let family = c3d::network_part_families()
        .into_iter()
        .find(|family| c3d::network_pipe_sizes(family).contains(&size.as_str()))?;
    Some((family, size))
}

/// The ends of a pipe's centre line, and its inside and outside diameters.
pub type PipeCut = ([f64; 3], [f64; 3], Option<f64>, Option<f64>);

/// A pipe network pipe (`AECC_PIPE`) as a section cuts it: its centre
/// line's ends, and its inside and outside diameters in drawing units where
/// its part definition has them (the outside only with a wall thickness).
pub fn pipe_cut_data(data: &ToolsetEntity, document: &document::Document) -> Option<PipeCut> {
    let (a, b) = data.pipe_ends()?;
    let size = part_size(document, &data.decode().handles);
    let inner = size.get("PipeInnerDiameter").or_else(|| size.get("BodyGeometry_Diameter")).copied().filter(|v| v.is_finite() && *v > 0.0);
    let outer = match (inner, size.get("WallThickness").copied()) {
        (Some(inner), Some(wall)) if wall.is_finite() && wall >= 0.0 => Some(inner + 2.0 * wall),
        _ => None,
    };
    Some(([a.x, a.y, a.z], [b.x, b.y, b.z], inner, outer))
}

/// The Properties fields of a structure's insertion point, which edit (its
/// elevation is the rim's); moving it takes the connected pipes' ends along.
pub const STRUCTURE_EASTING: &str = "ext_civil_structure_easting";
pub const STRUCTURE_NORTHING: &str = "ext_civil_structure_northing";
pub const STRUCTURE_ELEVATION: &str = "ext_civil_structure_elevation";

/// The Properties fields of a parcel's address and tax id (measured: the
/// Properties palette's Data rows, both editable).
pub const PARCEL_ADDRESS: &str = "ext_civil_parcel_address";
pub const PARCEL_TAX_ID: &str = "ext_civil_parcel_tax_id";
/// The parcel's Information rows the palette writes (measured: Style,
/// Parcel Area Label Style, Label Is Pinned, Name and Description).
pub const PARCEL_STYLE: &str = "ext_civil_parcel_style";
pub const PARCEL_AREA_LABEL_STYLE: &str = "ext_civil_parcel_area_label_style";
pub const PARCEL_PINNED: &str = "ext_civil_parcel_pinned";
pub const PARCEL_NAME_FIELD: &str = "ext_civil_parcel_name";
pub const PARCEL_DESCRIPTION: &str = "ext_civil_parcel_description";
pub const PARCEL_SHOW_TOOLTIPS: &str = "ext_civil_parcel_show_tooltips";
/// The Data row Parcel Number (measured: editable; a number another parcel
/// of the site has is refused).
pub const PARCEL_NUMBER_FIELD: &str = "ext_civil_parcel_number";

/// The Style row of a TIN, grid or volume surface (editable: the drawing's
/// surface styles).
pub const SURFACE_STYLE: &str = "ext_civil_surface_style";

/// The Style rows of an alignment and of a profile (editable: the drawing's
/// alignment and profile styles).
pub const ALIGNMENT_STYLE: &str = "ext_civil_alignment_style";
pub const PROFILE_STYLE: &str = "ext_civil_profile_style";

/// The drawing's styles of `kind` by name, sorted.
pub fn style_choices(document: &document::Document, kind: document::classes::aec::civil::CivilStyleKind) -> Vec<(String, Handle)> {
    let mut list = document::classes::aec::civil::civil_styles(document, kind);
    for style in &mut list {
        if style.0.is_empty() {
            style.0 = "Standard".into();
        }
    }
    list.sort_by_key(|s| s.0.to_lowercase());
    list
}

/// The drawing's surface styles by name, sorted: the `AECC_SURFACE_STYLE`
/// objects listed in the styles' collection (whose class is the same, but
/// whose owner is the style tree).
pub fn surface_style_choices(document: &document::Document) -> Vec<(String, Handle)> {
    let is_style = |o: &ToolsetObject| o.dxf_name == "AECC_SURFACE_STYLE";
    let mut list: Vec<(String, Handle)> = document
        .objects
        .iter()
        .filter_map(|(h, o)| match o {
            ObjectType::Civil(a) if is_style(a) && object_arch(document, a.owner.value()).is_some_and(is_style) => {
                Some((a.decode().strings.into_iter().next().filter(|s| !s.is_empty()).unwrap_or_else(|| "Standard".into()), *h))
            }
            _ => None,
        })
        .collect();
    list.sort_by_key(|s| s.0.to_lowercase());
    list
}

/// Whether `entity` is a parcel (a site's face, not the site itself).
pub fn is_parcel(entity: &EntityType) -> bool {
    matches!(entity, EntityType::Extended(e) if matches!(&e.data, ExtendedEntityData::Civil(a) if a.dxf_name == "AECC_PARCEL" && a.parcel_site().is_some()))
}

/// A parcel's Properties sections, as the palette shows them (measured):
/// Information (Style, Parcel Area Label Style, Label Is Pinned, Name,
/// Description) and Data (Parcel Site Name and Parcel Area read only;
/// Parcel Perimeter shows an editor but does not take a value, so it is
/// read only here too; Parcel Number, Parcel Address and Parcel Tax ID).
fn parcel_sections(data: &ToolsetEntity, handle: u64, document: &document::Document) -> Vec<crate::entities::object::PropSection> {
    use crate::entities::common::ro_prop;
    use crate::entities::object::{PropSection, PropValue, Property};
    let h = Handle::new(handle);
    let Some(p) = document::classes::aec::civil::parcel_properties(document, h) else { return Vec::new() };
    let info = document::classes::aec::civil::parcel_info(document, h).unwrap_or_default();
    let choices = document::classes::aec::civil::parcel_style_choices(document, "AeccCreateParcelFromObjects");
    let choice = |list: &[(String, Handle)], current: Handle| {
        let mut options: Vec<String> = list.iter().map(|s| s.0.clone()).collect();
        options.sort_by_key(|o| o.to_lowercase());
        let selected = list.iter().find(|s| s.1 == current).map(|s| s.0.clone()).unwrap_or_default();
        PropValue::Choice { selected, options }
    };
    let row = |label: &str, field: &'static str, value: PropValue| Property { label: crate::t!(label).into_owned(), field, value };
    let name = document::classes::aec::civil::parcel_name(document, h).unwrap_or_default();
    let information = vec![
        row("Style", PARCEL_STYLE, choice(&choices.parcel_styles, p.style)),
        row("Parcel Area Label Style", PARCEL_AREA_LABEL_STYLE, choice(&choices.area_label_styles, p.area_label_style)),
        row("Label Is Pinned", PARCEL_PINNED, PropValue::Choice { selected: if p.pinned { "True" } else { "False" }.into(), options: vec!["False".into(), "True".into()] }),
        row("Name", PARCEL_NAME_FIELD, PropValue::PlainText(name)),
        row("Description", PARCEL_DESCRIPTION, PropValue::PlainText(p.description)),
        row("Show Tooltips", PARCEL_SHOW_TOOLTIPS, PropValue::Choice { selected: crate::t!(if p.show_tooltips { "Yes" } else { "No" }).into_owned(), options: vec![crate::t!("Yes").into_owned(), crate::t!("No").into_owned()] }),
    ];
    let site = data.parcel_site().and_then(|s| match document.get_entity(Handle::new(s)) {
        Some(EntityType::Extended(x)) => match &x.data {
            ExtendedEntityData::Civil(a) => a.face_name().map(|n| n.0),
            _ => None,
        },
        _ => None,
    });
    let (area_unit, length_unit) = match document.header.insertion_units {
        6 => ("sq.m", "m"),
        2 => ("sq.ft", "'"),
        _ => ("", ""),
    };
    let (area, perimeter) = parcel_measures(data, document).unwrap_or_default();
    // The drawing's area and distance precisions (measured: 4 and 1 show
    // 40000.0000sq.m and 800.0m).
    let precision = document::classes::aec::civil::ambient_precision(document);
    let (area_places, length_places) = (precision.area.map_or(2, |p| p as usize), precision.distance.map_or(3, |p| p as usize));
    let number = data.parcel_face().map(|f| f.0).or_else(|| data.parcel_entries().map(|e| e.0)).unwrap_or_default();
    let text = |label: &str, field: &'static str, value: String| row(label, field, PropValue::PlainText(value));
    let mut data_rows = vec![
        ro_prop(crate::t!("Parcel Site Name").as_ref(), "ext_civil_parcel_site", site.unwrap_or_default()),
        ro_prop(crate::t!("Parcel Area").as_ref(), "ext_civil_parcel_area", format!("{area:.area_places$}{area_unit}")),
        ro_prop(crate::t!("Parcel Perimeter").as_ref(), "ext_civil_parcel_perimeter", format!("{perimeter:.length_places$}{length_unit}")),
        text("Parcel Number", PARCEL_NUMBER_FIELD, number.to_string()),
    ];
    // Measured: a parcel without an address or tax ID shows neither row.
    if let Some(a) = info.address {
        data_rows.push(text("Parcel Address", PARCEL_ADDRESS, a));
    }
    if let Some(t) = info.tax_id {
        data_rows.push(text("Parcel Tax ID", PARCEL_TAX_ID, t.to_string()));
    }
    vec![
        PropSection { title: crate::t!("Information").into_owned(), props: information },
        PropSection { title: crate::t!("Data").into_owned(), props: data_rows },
    ]
}

/// A parcel's area and perimeter from its site's topology: each face's
/// outer loop less its holes, arcs exact.
fn parcel_measures(data: &ToolsetEntity, document: &document::Document) -> Option<(f64, f64)> {
    let faces: Vec<i32> = match data.parcel_entries() {
        Some((_, parts)) => parts.into_iter().flat_map(|e| e.faces).collect(),
        None => vec![data.parcel_face()?.1],
    };
    let Some(EntityType::Extended(site)) = document.get_entity(Handle::new(data.parcel_site()?)) else { return None };
    let ExtendedEntityData::Civil(sa) = &site.data else { return None };
    let Some(ObjectType::Civil(o)) = document.objects.get(&Handle::new(sa.typed_handles().get(5)?.0)) else { return None };
    let t = o.topology()?;
    let (mut area, mut perimeter) = (0.0, 0.0);
    for f in faces {
        let mut areas = Vec::new();
        for run in t.face_boundary(f) {
            let (mut a, mut len) = (0.0, 0.0);
            for w in run.windows(2) {
                let ((p, bulge), (q, _)) = (w[0], w[1]);
                a += (p.x * q.y - q.x * p.y) / 2.0;
                let chord = ((q.x - p.x).powi(2) + (q.y - p.y).powi(2)).sqrt();
                if bulge.abs() < 1e-12 {
                    len += chord;
                } else {
                    let sweep = 4.0 * bulge.abs().atan();
                    let r = chord / (2.0 * (sweep / 2.0).sin());
                    len += r * sweep;
                    a += bulge.signum() * r * r / 2.0 * (sweep - sweep.sin());
                }
            }
            areas.push(a.abs());
            perimeter += len;
        }
        let outer = areas.iter().cloned().fold(0.0, f64::max);
        area += outer - (areas.iter().sum::<f64>() - outer);
    }
    Some((area, perimeter))
}

/// The Properties fields of the style a surface has: the parts it shows in
/// plan and its contour intervals.
pub const SURFACE_STYLE_TRIANGLES: &str = "ext_civil_surface_style_triangles";
pub const SURFACE_STYLE_BORDER: &str = "ext_civil_surface_style_border";
pub const SURFACE_STYLE_CONTOURS: &str = "ext_civil_surface_style_contours";
pub const SURFACE_MINOR_INTERVAL: &str = "ext_civil_surface_minor_interval";
pub const SURFACE_MAJOR_INTERVAL: &str = "ext_civil_surface_major_interval";

/// The plan components of a surface style a Properties field shows or hides.
pub fn surface_style_parts(field: &str) -> &'static [usize] {
    match field {
        SURFACE_STYLE_TRIANGLES => &[SURFACE_TRIANGLES],
        SURFACE_STYLE_BORDER => &[SURFACE_BOUNDARY],
        SURFACE_STYLE_CONTOURS => &[SURFACE_MAJOR_CONTOUR, SURFACE_MINOR_CONTOUR],
        _ => &[],
    }
}

/// `(minor, major)` contour intervals of the surface style `style`.
pub fn surface_style_intervals(doc: &document::Document, style: Handle) -> Option<(f64, f64)> {
    object_arch(doc, style.value())?.surface_contour_intervals()
}

/// Whether the surface style `style` shows component `part` in plan.
pub fn surface_style_shows(doc: &document::Document, style: Handle, part: usize) -> bool {
    let parts = object_arch(doc, style.value()).map(|o| o.display_components(|h| doc.layers.iter().any(|l| l.handle.value() == h)));
    parts.is_some_and(|p| p.get(part).is_some_and(|c| c.visible))
}

/// The entry of the Style row that gives a surface a copy of its style.
pub fn new_surface_style_entry() -> String {
    crate::t!("<Copy of this style for this surface>").into_owned()
}

/// The rows of a surface's style under its Style row: the style's parts in
/// plan and contour intervals (every surface with the style follows a change).
fn surface_style_rows(document: &document::Document, surface: u64) -> Vec<crate::entities::object::Property> {
    use crate::entities::object::{PropValue, Property};
    let Some(style) = document::classes::aec::civil::surface_style(document, Handle::new(surface)) else { return Vec::new() };
    let row = |label: &str, field: &'static str, value: PropValue| Property { label: crate::t!(label).into_owned(), field, value };
    let mut rows = Vec::new();
    let parts = object_arch(document, style.value()).map(|o| o.display_components(|h| document.layers.iter().any(|l| l.handle.value() == h))).unwrap_or_default();
    for (label, field) in [("Triangles", SURFACE_STYLE_TRIANGLES), ("Border", SURFACE_STYLE_BORDER), ("Contours", SURFACE_STYLE_CONTOURS)] {
        let shown = surface_style_parts(field).iter().any(|i| parts.get(*i).is_some_and(|c| c.visible));
        rows.push(row(label, field, PropValue::Choice { selected: crate::t!(if shown { "Yes" } else { "No" }).into_owned(), options: vec![crate::t!("Yes").into_owned(), crate::t!("No").into_owned()] }));
    }
    if let Some((minor, major)) = surface_style_intervals(document, style) {
        rows.push(crate::entities::common::edit_prop(crate::t!("Minor contour interval").as_ref(), SURFACE_MINOR_INTERVAL, minor));
        rows.push(crate::entities::common::edit_prop(crate::t!("Major contour interval").as_ref(), SURFACE_MAJOR_INTERVAL, major));
    }
    rows
}

/// Number, name, description and position of a selected COGO point.
pub fn properties(entity: &EntityType, document: &document::Document) -> Vec<crate::entities::object::PropSection> {
    use crate::entities::common::ro_prop;
    let EntityType::Extended(e) = entity else { return Vec::new() };
    let ExtendedEntityData::Civil(data) = &e.data else { return Vec::new() };
    if data.dxf_name == "AECC_PARCEL" && data.parcel_site().is_some() {
        return parcel_sections(data, e.common.handle.value(), document);
    }
    let Some(point) = cogo_point_of(data, document) else { return other_properties(data, e.common.handle.value(), document) };
    // The styles the point draws with: its group's, or its own.
    let (point_style, label_style) = point_styles(&point, document);
    let style_name = |h: u64| {
        object_arch(document, h)
            .filter(|_| h != 0)
            .map(|o| o.decode().strings.into_iter().next().filter(|s| !s.is_empty()).unwrap_or_else(|| "Standard".into()))
            .unwrap_or_default()
    };
    vec![crate::entities::object::PropSection {
        title: crate::t!("Class").into_owned(),
        props: vec![
            ro_prop(crate::t!("Point Number").as_ref(), "ext_civil_point_number", point.number.to_string()),
            crate::entities::object::Property {
                label: crate::t!("Name").into_owned(),
                field: COGO_POINT_NAME,
                value: crate::entities::object::PropValue::PlainText(point.name.clone().unwrap_or_default()),
            },
            ro_prop(crate::t!("Description").as_ref(), "ext_civil_description", point.description.clone().unwrap_or_default()),
            ro_prop(crate::t!("Point Style").as_ref(), "ext_civil_point_style", style_name(point_style)),
            ro_prop(crate::t!("Point Label Style").as_ref(), "ext_civil_point_label_style", style_name(label_style)),
            ro_prop(crate::t!("Easting").as_ref(), "ext_civil_easting", format!("{:.4}", point.position.x)),
            ro_prop(crate::t!("Northing").as_ref(), "ext_civil_northing", format!("{:.4}", point.position.y)),
            ro_prop(
                crate::t!("Elevation").as_ref(),
                "ext_civil_elevation",
                if has_elevation(point.position.z) { format!("{:.4}", point.position.z) } else { String::new() },
            ),
        ],
    }]
}

/// A read-only row of the panel, `label` in the user's language.
fn row(label: &str, field: &'static str, value: String) -> crate::entities::object::Property {
    crate::entities::common::ro_prop(crate::t!(label).as_ref(), field, value)
}

/// Read-only rows of the civil records the codec names: sample lines, view frames, match
/// lines, survey figures and networks, superelevation views.
fn other_properties(data: &ToolsetEntity, handle: u64, document: &document::Document) -> Vec<crate::entities::object::PropSection> {
    // The name of the civil record `h` (its third text, an alignment's fourth).
    let name_of = |h: u64| match document.get_entity(Handle::new(h)) {
        Some(EntityType::Extended(x)) => match &x.data {
            ExtendedEntityData::Civil(a) => a.alignment_name().or_else(|| a.decode().strings.get(2).cloned()).unwrap_or_default(),
            _ => String::new(),
        },
        _ => String::new(),
    };
    // The Style row of an object of `kind`; none when its style is not read.
    let style_row = |field: &'static str, kind: c3d::CivilStyleKind, current: Option<Handle>| {
        current.map(|current| {
            let list = style_choices(document, kind);
            crate::entities::object::Property {
                label: crate::t!("Style").into_owned(),
                field,
                value: crate::entities::object::PropValue::Choice {
                    selected: list.iter().find(|s| s.1 == current).map(|s| s.0.clone()).unwrap_or_default(),
                    options: list.into_iter().map(|s| s.0).collect(),
                },
            }
        })
    };
    let rows = match data.dxf_name.as_str() {
        "AECC_ALIGNMENT" => [row("Name", "ext_civil_name", data.alignment_name().unwrap_or_default())]
            .into_iter()
            .chain(style_row(ALIGNMENT_STYLE, c3d::CivilStyleKind::Alignment, c3d::alignment_style(document, Handle::new(handle))))
            .collect(),
        "AECC_PROFILE" => [row("Name", "ext_civil_name", data.profile_name().unwrap_or_default())]
            .into_iter()
            .chain(style_row(PROFILE_STYLE, c3d::CivilStyleKind::Profile, c3d::profile_style(document, Handle::new(handle))))
            .collect(),
        "AECC_SAMPLE_LINE" => vec![
            row("Name", "ext_civil_name", data.decode().strings.get(2).cloned().unwrap_or_default()),
            row("Station", "ext_civil_station", data.sample_line_station().map(|s| format!("{s:.3}")).unwrap_or_default()),
        ],
        "AECC_VIEWFRAME" => match data.view_frame() {
            Some(f) => vec![
                row("Name", "ext_civil_name", f.name),
                row("Match line before", "ext_civil_before", name_of(f.match_line_before)),
                row("Match line after", "ext_civil_after", name_of(f.match_line_after)),
            ],
            None => Vec::new(),
        },
        "AECC_MATCHLINE" => match data.match_line() {
            Some(m) => vec![
                row("Name", "ext_civil_name", m.name),
                row("View frame before", "ext_civil_before", name_of(m.view_frame_before)),
                row("View frame after", "ext_civil_after", name_of(m.view_frame_after)),
            ],
            None => Vec::new(),
        },
        "AECC_SVFIGURE" => match data.survey_figure() {
            Some(f) => vec![row("Name", "ext_civil_name", f.name), row("Site", "ext_civil_site", f.site)],
            None => Vec::new(),
        },
        // A surface's name and description; a grid's spacing, orientation
        // and size; a volume surface's base and comparison.
        "AECC_TIN_SURFACE" | "AECC_GRID_SURFACE" => surface_rows(data, handle, document),
        // A pipe's ends and plan length, and its slope, which edits: the
        // fall from start to end over the plan length, as the palette reads
        // it (a pipe 2 % down toward its end shows 2.00%).
        "AECC_PIPE" => match data.pipe_ends() {
            Some((a, b)) => pipe_rows(data, document, (a, b)),
            None => Vec::new(),
        },
        "AECC_STRUCTURE" => data
            .structure_position()
            .map(|p| {
                let edit = |label: &str, field: &'static str, v: f64| crate::entities::object::Property {
                    label: crate::t!(label).into_owned(),
                    field,
                    value: crate::entities::object::PropValue::PlainText(format!("{v:.3}")),
                };
                let mut rows = vec![edit("Easting", STRUCTURE_EASTING, p.x), edit("Northing", STRUCTURE_NORTHING, p.y), edit("Elevation", STRUCTURE_ELEVATION, p.z)];
                // The size fields of its catalog family: a listed field is a
                // choice of the catalog's values, a ranged one is typed.
                if let Some((family, values)) = structure_part_size(data, document) {
                    for (code, choice) in c3d::network_structure_size_fields(&family) {
                        let (Some(&(_, field, label)), Some(&(_, value))) =
                            (STRUCTURE_SIZE_FIELDS.iter().find(|f| f.0 == code), values.iter().find(|v| v.0 == code))
                        else {
                            continue;
                        };
                        let value = match choice {
                            c3d::StructureSizeChoice::List(list) => crate::entities::object::PropValue::Choice {
                                selected: format!("{value}"),
                                options: list.iter().map(|v| format!("{v}")).collect(),
                            },
                            // A ranged height follows the structure's rim and
                            // sump, not its catalog size.
                            c3d::StructureSizeChoice::Range(..) => crate::entities::object::PropValue::ReadOnly(format!("{value}")),
                        };
                        rows.push(crate::entities::object::Property { label: label.to_string(), field, value });
                    }
                }
                rows
            })
            .unwrap_or_default(),
        "AECC_CATCHMENT" | "AECC_INTERSECTION" | "AECC_MASSHAULLINE" => vec![row("Name", "ext_civil_name", data.decode().strings.get(2).cloned().unwrap_or_default())],
        "AECC_SVNETWORK" => data.survey_network_name().map(|n| vec![row("Name", "ext_civil_name", n)]).unwrap_or_default(),
        "AECC_SUPERELEVATION_DIAGRAM_VIEW" => match data.superelevation_view() {
            Some(v) => vec![row("Name", "ext_civil_name", v.name), row("Alignment", "ext_civil_alignment", name_of(v.alignment))],
            None => Vec::new(),
        },
        _ => Vec::new(),
    };
    if rows.is_empty() {
        return Vec::new();
    }
    vec![crate::entities::object::PropSection { title: crate::t!("Class").into_owned(), props: rows }]
}

/// A pipe's ends, plan length, part size and slope.
fn pipe_rows(data: &ToolsetEntity, document: &document::Document, (a, b): (document::types::Vector3, document::types::Vector3)) -> Vec<crate::entities::object::Property> {
    let plan = (b.x - a.x).hypot(b.y - a.y);
    let mut rows = vec![
        row("Start Point", "ext_civil_pipe_start", format!("{:.3}, {:.3}, {:.3}", a.x, a.y, a.z)),
        row("End Point", "ext_civil_pipe_end", format!("{:.3}, {:.3}, {:.3}", b.x, b.y, b.z)),
        row("Length", "ext_civil_pipe_length", format!("{plan:.3}")),
    ];
    if let Some((family, size)) = pipe_part_size(data, document) {
        rows.push(crate::entities::object::Property {
            label: crate::t!("Part Size").into_owned(),
            field: PIPE_PART_SIZE,
            value: crate::entities::object::PropValue::Choice {
                selected: size,
                options: {
                    // By size, as the catalog lists them.
                    let mut sizes: Vec<String> = c3d::network_pipe_sizes(family).into_iter().map(String::from).collect();
                    let number = |s: &String| s.split(|c: char| !c.is_ascii_digit() && c != '.').find(|t| !t.is_empty()).and_then(|t| t.parse::<f64>().ok()).unwrap_or(0.0);
                    sizes.sort_by(|a, b| number(a).total_cmp(&number(b)).then_with(|| a.cmp(b)));
                    sizes
                },
            },
        });
    }
    if plan > 0.0 {
        rows.push(crate::entities::object::Property {
            label: crate::t!("Slope").into_owned(),
            field: PIPE_SLOPE,
            value: crate::entities::object::PropValue::PlainText(format!("{:.2}%", (a.z - b.z) / plan * 100.0)),
        });
    }
    rows
}

/// A surface's name, description and style; a grid's spacing, orientation and
/// size; a volume surface's base, comparison and volumes.
fn surface_rows(data: &ToolsetEntity, handle: u64, document: &document::Document) -> Vec<crate::entities::object::Property> {
    let strings = data.decode().strings;
    let name = data.surface_name().unwrap_or_default();
    let description = strings.iter().position(|s| *s == name).and_then(|k| strings.get(k + 1)).cloned().unwrap_or_default();
    let mut rows = vec![row("Name", "ext_civil_name", name), row("Description", "ext_civil_description", description)];
    if let Some(current) = c3d::surface_style(document, Handle::new(handle)) {
        let list = surface_style_choices(document);
        let copy = (new_surface_style_entry(), current);
        rows.push(crate::entities::object::Property {
            label: crate::t!("Style").into_owned(),
            field: SURFACE_STYLE,
            value: crate::entities::object::PropValue::Choice {
                selected: list.iter().find(|s| s.1 == current).map(|s| s.0.clone()).unwrap_or_default(),
                options: list.into_iter().chain([copy]).map(|s| s.0).collect(),
            },
        });
    }
    rows.extend(surface_style_rows(document, handle));
    if let Some(g) = grid_surface(data) {
        rows.push(row("Grid X-spacing", "ext_civil_grid_x", format!("{:.3}", g.spacing.x)));
        rows.push(row("Grid Y-spacing", "ext_civil_grid_y", format!("{:.3}", g.spacing.y)));
        rows.push(row("Orientation", "ext_civil_grid_orientation", format!("{:.4}", g.orientation.to_degrees())));
        rows.push(row("Columns", "ext_civil_grid_columns", g.columns.len().to_string()));
        rows.push(row("Rows", "ext_civil_grid_rows", g.rows.to_string()));
        if let Some((lo, hi)) = g.elevation_range() {
            rows.push(row("Minimum elevation", "ext_civil_min_elevation", format!("{lo:.3}")));
            rows.push(row("Maximum elevation", "ext_civil_max_elevation", format!("{hi:.3}")));
        }
    }
    let volume = data.tin_definitions().and_then(|(d, _)| d.into_iter().find(|d| matches!(d.operation, document::classes::aec::civil::TinOperation::TinVolume { .. } | document::classes::aec::civil::TinOperation::GridVolume { .. })));
    if let Some(d) = volume {
        rows.push(row("Base Surface", "ext_civil_base_surface", d.sources.get(1).map(|h| surface_name_of(document, *h)).unwrap_or_default()));
        rows.push(row("Comparison Surface", "ext_civil_comparison_surface", d.sources.first().map(|h| surface_name_of(document, *h)).unwrap_or_default()));
        let (cut_factor, fill_factor) = match d.operation {
            document::classes::aec::civil::TinOperation::TinVolume { cut_factor, fill_factor } | document::classes::aec::civil::TinOperation::GridVolume { cut_factor, fill_factor, .. } => (cut_factor, fill_factor),
            _ => (1.0, 1.0),
        };
        rows.push(row("Cut Factor", "ext_civil_cut_factor", format!("{cut_factor:.3}")));
        rows.push(row("Fill Factor", "ext_civil_fill_factor", format!("{fill_factor:.3}")));
        if let Some(surface) = surface_tin(data) {
            // Adjusted by the factors.
            let report = ocs_tin::volume::volume_report(surface.visible_triangles().map(|t| t.map(engine_point)));
            let (cut, fill) = (report.cut * cut_factor, report.fill * fill_factor);
            rows.push(row("Cut volume", "ext_civil_cut_volume", format!("{cut:.3}")));
            rows.push(row("Fill volume", "ext_civil_fill_volume", format!("{fill:.3}")));
            rows.push(row("Net volume", "ext_civil_net_volume", format!("{:.3}", fill - cut)));
            let (cut_area, fill_area, total_area) = (report.cut_area, report.fill_area, report.area);
            rows.push(row("Cut area", "ext_civil_cut_area", format!("{cut_area:.3}")));
            rows.push(row("Fill area", "ext_civil_fill_area", format!("{fill_area:.3}")));
            rows.push(row("Total area", "ext_civil_total_area", format!("{total_area:.3}")));
        }
    }
    rows
}

fn surface_name_of(document: &document::Document, h: u64) -> String {
    match document.get_entity(Handle::new(h)) {
        Some(EntityType::Extended(x)) => match &x.data {
            ExtendedEntityData::Civil(a) => a.surface_name().unwrap_or_default(),
            _ => String::new(),
        },
        _ => String::new(),
    }
}

pub(super) fn shown_stations(alignment: Option<&ToolsetEntity>) -> impl Fn(f64) -> f64 {
    // Reading them solves the whole alignment, and every label asks.
    let equations = alignment.map(|a| cached(a, 0xC0Eu64 << 48, |a| Some(a.alignment_station_equations()))).unwrap_or_default();
    move |raw| display_station(&equations, raw)
}

/// The alignment among `handles`.
pub(super) fn alignment_among<'a>(document: &'a document::Document, handles: &[u64]) -> Option<&'a ToolsetEntity> {
    handles.iter().find_map(|h| arch_of(document, *h, CivilKind::Alignment))
}
