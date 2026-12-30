//! The properties each kind of object has, without a drawing: read off a
//! sample object of the kind, so the list is that of the Properties palette.
//! The customization window offers them.

use std::borrow::Cow;

use document::entities as e;
use document::types::Vector3;
use document::{EntityType, Handle};

use crate::entities::common::ro_prop;
use crate::entities::dispatch;
use crate::entities::object::{PropSection, Property};
use crate::t;

/// The property an object row belongs to: the X, Y and Z of a point are one.
/// The axis ends the field: `center_x`, or a short last part as `li_px`.
pub fn property_id(field: &str) -> &str {
    let Some(base) = field.strip_suffix(['x', 'y', 'z']) else {
        return field;
    };
    if let Some(base) = base.strip_suffix('_').filter(|base| !base.is_empty()) {
        return base;
    }
    let (_, last) = base.rsplit_once('_').unwrap_or(("", ""));
    match last.as_bytes() {
        [letter] | [letter, b'0'..=b'9'] if letter.is_ascii_lowercase() => base,
        _ => field,
    }
}

/// The rows of an attribute or block parameter, which differ from one block
/// to the next: shown or not as a whole.
pub const ATTRIBUTES: &str = "attr";
pub const BLOCK_PARAMETERS: &str = "block_parameters";

/// The property `row` belongs to, as [`property_id`] has it: one for all
/// attributes, one for all parameters of a block.
pub fn row_id(row: &Property) -> &str {
    use crate::entities::object::PropValue as V;
    match row.value {
        V::AttrText { .. } => ATTRIBUTES,
        V::BlockNumber { .. } | V::BlockChoice { .. } => BLOCK_PARAMETERS,
        _ => property_id(row.field),
    }
}

/// Whether `entity` is a closed line, which has an area.
pub fn is_closed(entity: &EntityType) -> bool {
    match entity {
        EntityType::LwPolyline(line) => line.is_closed,
        EntityType::Polyline(line) => line.is_closed(),
        EntityType::Polyline2D(line) => line.is_closed(),
        EntityType::Polyline3D(line) => line.is_closed(),
        EntityType::Spline(spline) => spline.flags.closed || spline.flags.periodic,
        EntityType::Ellipse(ellipse) => crate::entities::ellipse::is_closed(ellipse),
        _ => false,
    }
}

/// The sections of an object of `kind` (a key as `CIRCLE`), a row for each
/// property. Kinds that vary (a dimension) have the rows of every variety.
/// A kind without a sample has the rows every object has.
pub fn sections_for(kind: &str) -> Vec<PropSection> {
    let mut out: Vec<PropSection> = Vec::new();
    let samples = samples(kind);
    if samples.is_empty() && !matches!(kind, "FACE" | "EDGE" | "VERTEX") {
        out.push(crate::entities::properties::general_section(
            &EntityType::Point(e::Point::default()),
        ));
    }
    for entity in samples {
        for section in dispatch::properties_sectioned(Handle::NULL, &entity, &[]) {
            join(&mut out, section);
        }
    }
    for (title, props) in added(kind) {
        join(&mut out, PropSection { title, props });
    }
    out.retain(|section| !section.props.is_empty());
    out
}

/// Add the rows of `section` that `out` has none for.
fn join(out: &mut Vec<PropSection>, section: PropSection) {
    for property in section.props {
        let id = property_id(property.field);
        let have = |p: &Property| property_id(p.field) == id;
        if id.is_empty() || out.iter().any(|s| s.props.iter().any(have)) {
            continue;
        }
        match out.iter_mut().find(|s| s.title == section.title) {
            Some(into) => into.props.push(property),
            None => out.push(PropSection {
                title: section.title.clone(),
                props: vec![property],
            }),
        }
    }
}

/// Sample objects of `kind`; the first is the plain one.
fn samples(kind: &str) -> Vec<EntityType> {
    use e::{Dimension as D, SurfaceKind as S, UnderlayType as U};
    use EntityType as E;
    let (o, x, y) = (
        Vector3::ZERO,
        Vector3::new(1.0, 0.0, 0.0),
        Vector3::new(0.0, 1.0, 0.0),
    );
    let surface = |kind: S| E::Surface(Box::new(e::Surface::new(kind)));
    let underlay = |kind: U| E::Underlay(Box::new(e::Underlay::new(kind)));
    let dim = |dimension: D| E::Dimension(Box::new(dimension));
    let one = match kind.to_ascii_uppercase().as_str() {
        "2DPOLYLINE" => E::Polyline2D(Box::default()),
        "3DFACE" => E::Face3D(Box::new(e::Face3D::new(o, x, y, y))),
        "3DPOLYLINE" => E::Polyline3D(Box::default()),
        "3DSOLID" => E::Solid3D(Box::default()),
        "ACAD_TABLE" | "KEYNOTE_LEGEND" => E::Table(Box::default()),
        "ARC" => E::Arc(e::Arc::default()),
        "ATTDEF" => E::AttributeDefinition(Box::default()),
        "ARRAY" | "PATHARRAY" | "POLARARRAY" | "ATTBLOCKREF" | "ATTDYNBLOCKREF" | "BLOCKREF"
        | "DYNBLOCKREF" | "REVIEWNOTE" | "XREF" => {
            E::Insert(Box::new(e::Insert::new(String::new(), o)))
        }
        "BODY" => E::Body(Box::default()),
        "CENTERLINE" | "CENTERMARK" | "LINE" => E::Line(e::Line::default()),
        "CIRCLE" => E::Circle(e::Circle::default()),
        "COMPOSITE_SURFACE" | "SURFACE" => surface(S::Generic),
        "PLANESURF" => surface(S::Plane),
        "EXTRUDEDSURFACE" => surface(S::Extruded),
        "LOFTEDSURFACE" => surface(S::Lofted),
        "REVOLVEDSURFACE" => surface(S::Revolved),
        "SWEPTSURFACE" => surface(S::Swept),
        "NURBSURFACE" => surface(S::Nurb),
        "PDFUNDERLAY" => underlay(U::Pdf),
        "DWFUNDERLAY" => underlay(U::Dwf),
        "DGNUNDERLAY" => underlay(U::Dgn),
        "DIMENSION" => {
            return vec![
                dim(D::Linear(e::DimensionLinear::new(o, x))),
                dim(D::Radius(e::DimensionRadius::new(o, x))),
                dim(D::Angular3Pt(e::DimensionAngular3Pt::new(o, x, y))),
                dim(D::Ordinate(e::DimensionOrdinate::new(o, x, true))),
            ];
        }
        "ELLIPSE" => E::Ellipse(Box::default()),
        "HATCH" => E::Hatch(Box::default()),
        "HELIX" => E::Helix(Box::default()),
        "IMAGE" => E::RasterImage(Box::default()),
        "LEADER" => E::Leader(Box::default()),
        "LIGHT" => E::Light(Box::default()),
        "LISTED_VIEWPORT" | "VIEWPORT" => E::Viewport(Box::default()),
        "LWPOLYLINE" => E::LwPolyline(e::LwPolyline::default()),
        "MESH" => E::Mesh(Box::default()),
        "MLINE" => E::MLine(Box::default()),
        "MTEXT" => E::MText(Box::default()),
        "MULTILEADER" => E::MultiLeader(Box::default()),
        "OLE2FRAME" => E::Ole2Frame(Box::new(e::Ole2Frame::new())),
        "POINT" => E::Point(e::Point::default()),
        "RAY" => E::Ray(e::Ray::default()),
        "REGION" => E::Region(Box::default()),
        "SHAPE" => E::Shape(Box::default()),
        "SOLID" => E::Solid(Box::new(e::Solid::new(o, x, y, y))),
        "SPLINE" => E::Spline(Box::default()),
        "TEXT" => E::Text(Box::default()),
        "TOLERANCE" => E::Tolerance(Box::default()),
        "WIPEOUT" => E::Wipeout(Box::default()),
        "XLINE" => E::XLine(e::XLine::default()),
        _ => return Vec::new(),
    };
    vec![one]
}

/// The rows of `kind` that need more than the object alone: its place in the
/// drawing, or its shape worked out.
fn added(kind: &str) -> Vec<(String, Vec<Property>)> {
    let row = |label: Cow<'_, str>, field: &'static str| ro_prop(&label, field, "");
    let kind = kind.to_ascii_uppercase();
    let associative = || row(t!("Associative"), "associative");
    let mut out = Vec::new();
    match kind.as_str() {
        "FACE" => out.push((t!("Geometry"), vec![row(t!("Area"), "picked_area")])),
        "EDGE" => out.push((
            t!("Geometry"),
            vec![
                row(t!("Length"), "picked_length"),
                row(t!("Start point"), "picked_start"),
                row(t!("End point"), "picked_end"),
                row(t!("Delta Z"), "picked_rise"),
                row(t!("Slope"), "picked_slope"),
            ],
        )),
        "VERTEX" => out.push((t!("Geometry"), vec![row(t!("Position"), "picked_position")])),
        "DIMENSION" => out.push((
            t!("General"),
            vec![
                row(t!("Association status"), "association_status"),
                associative(),
            ],
        )),
        "LEADER" | "CENTERLINE" | "CENTERMARK" => out.push((t!("General"), vec![associative()])),
        "VIEWPORT" => out.push((
            t!("Misc"),
            vec![
                row(t!("Frozen Layers"), "frozen_layers"),
                row(t!("UCS Name"), "vp_ucs_name"),
                row(t!("Named View"), "vp_named_view"),
            ],
        )),
        "BLOCKREF" | "DYNBLOCKREF" | "ATTBLOCKREF" | "ATTDYNBLOCKREF" | "REVIEWNOTE" => {
            out.push((
                t!("Geometry"),
                vec![
                    row(t!("Uniform scale"), "ins_uniform"),
                    row(t!("Scale"), "u_scale"),
                ],
            ));
            out.push((t!("Attributes"), vec![row(t!("Attributes"), ATTRIBUTES)]));
            out.push((t!("Custom"), vec![row(t!("Parameters"), BLOCK_PARAMETERS)]));
        }
        _ => {}
    }
    if matches!(kind.as_str(), "3DSOLID" | "BODY" | "MESH") || kind.ends_with("SURFACE") {
        out.push((
            t!("Mass Properties"),
            vec![
                row(t!("Surface Area"), "mesh_surface_area"),
                row(t!("Volume"), "mesh_volume"),
                row(t!("Centroid"), "mesh_centroid"),
            ],
        ));
    }
    out.into_iter()
        .map(|(title, rows): (Cow<'_, str>, _)| (title.into_owned(), rows))
        .collect()
}
