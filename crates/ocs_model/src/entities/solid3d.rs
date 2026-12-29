// Grippable + PropertyEditable for Solid3D, Region, Body.
//
// Shared grips and properties for modeler entities.

use crate::entities::common::{
    center_grip, edit_prop as edit, format_area, format_length, parse_prop, ro_prop as ro, PropKind,
};
use crate::entities::traits::{Grippable, PropertyEditable, Transformable};
use crate::entities::transform::EntityTransform;
use crate::entities::object::{GripApply, GripDef, PropSection};
use crate::t;
use document::entities::{Body, Region, Solid3D, Surface};
use document::xdata::{ExtendedDataRecord, XDataValue};
use ocs_geom::space::polygon;
use document::SabReader;
use document::SatDocument;
use ocs_solid::model::Brep;

/// Shared transform for the ACIS volume entities. Translate / rotate / scale
/// delegate to document (which composes the move into the solid's ACIS
/// placement), and mirror delegates via a reflection transform. Without this
/// the entity dispatcher treated solids as non-transformable, so a moved or
/// pasted solid stayed at its original ACIS placement.
macro_rules! impl_acis_transformable {
    ($ty:ty) => {
        impl Transformable for $ty {
            fn apply_transform(&mut self, t: &EntityTransform) {
                crate::entities::transform::apply_standard_entity_transform(
                    self,
                    t,
                    |e, p1, p2| {
                        let m = crate::entities::transform::reflection_about_xy_line(p1, p2);
                        document::Entity::apply_transform(e, &m);
                    },
                );
            }
        }
    };
}
impl_acis_transformable!(Solid3D);
impl_acis_transformable!(Region);
impl_acis_transformable!(Body);
impl_acis_transformable!(Surface);

// ── shared helpers ────────────────────────────────────────────────────────────

pub fn dvec3(v: &document::types::Vector3) -> glam::DVec3 {
    glam::DVec3::new(v.x, v.y, v.z)
}

pub fn translate_acis_entity<T: document::Entity>(entity: &mut T, d: glam::DVec3) {
    document::Entity::translate(entity, document::types::Vector3::new(d.x, d.y, d.z));
}

pub fn yes_no(value: bool) -> &'static str {
    if value {
        "Yes"
    } else {
        "No"
    }
}

pub const SURFACE_PROPERTIES_APP: &str = "OCS_SURFACE_PROPERTIES";

#[derive(Clone, Copy)]
pub struct SurfacePropertyState {
    pub isolines: bool,
    pub maintain_associativity: bool,
    pub show_associativity: bool,
}

pub fn surface_property_state(surface: &Surface) -> SurfacePropertyState {
    let defaults = SurfacePropertyState {
        isolines: true,
        maintain_associativity: surface.history_handle.is_some(),
        show_associativity: false,
    };
    let Some(record) = surface
        .common
        .extended_data
        .get_record(SURFACE_PROPERTIES_APP)
    else {
        return defaults;
    };
    let mut values = record.values.iter().filter_map(|value| match value {
        XDataValue::Integer16(value) => Some(*value),
        _ => None,
    });
    let Some(version) = values.next() else {
        return defaults;
    };
    if version != 1 {
        return defaults;
    }
    SurfacePropertyState {
        isolines: values.next().map_or(defaults.isolines, |value| value == 0),
        maintain_associativity: values
            .next()
            .map_or(defaults.maintain_associativity, |value| value != 0),
        show_associativity: values
            .next()
            .map_or(defaults.show_associativity, |value| value != 0),
    }
}

pub fn surface_property_xdata_values(state: SurfacePropertyState) -> Vec<XDataValue> {
    vec![
        XDataValue::Integer16(1),
        XDataValue::Integer16(if state.isolines { 0 } else { 1 }),
        XDataValue::Integer16(state.maintain_associativity as i16),
        XDataValue::Integer16(state.show_associativity as i16),
    ]
}

pub fn write_surface_property_state(surface: &mut Surface, state: SurfacePropertyState) {
    let mut record = ExtendedDataRecord::new(SURFACE_PROPERTIES_APP);
    record.values = surface_property_xdata_values(state);
    surface.common.extended_data.upsert_record(record);
}

/// Upper bound for the header `$ISOLINES` value handed to tessellation —
/// the Options slider's own ceiling ("Isolines per surface", 0..=64).
pub const MAX_HEADER_ISOLINES: i16 = 64;

/// Upper bound for per-surface `u/v_isolines` — the plugin editor's
/// writable range for those fields (0..=200).
pub const MAX_SURFACE_ISOLINES: i16 = 200;

/// Header `$ISOLINES` (file- or command-controlled `i16`) → the bounded
/// per-face isolate count handed to the kernel, which draws `0..count`
/// isolines per face with no ceiling of its own.
pub fn clamp_header_isolines(raw: i16) -> usize {
    raw.clamp(0, MAX_HEADER_ISOLINES) as usize
}

pub fn surface_isoline_counts(surface: &Surface) -> [usize; 2] {
    [
        surface.u_isolines.clamp(0, MAX_SURFACE_ISOLINES) as usize,
        surface.v_isolines.clamp(0, MAX_SURFACE_ISOLINES) as usize,
    ]
}

pub fn handle_text(handle: Option<document::Handle>) -> String {
    handle
        .filter(|handle| handle.is_valid())
        .map(|handle| format!("{:X}", handle.value()))
        .unwrap_or_else(|| "None".to_string())
}

pub fn acis_sections(
    acis: &document::entities::AcisData,
    wires: &[document::entities::Wire],
    silhouettes: &[document::entities::Silhouette],
    history: Option<document::Handle>,
) -> Vec<PropSection> {
    let mut wire_types = [0usize; 5];
    let mut transformed = 0usize;
    let mut points = 0usize;
    for wire in wires {
        let index = match wire.wire_type {
            document::entities::WireType::Silhouette => 1,
            document::entities::WireType::VisibleEdge => 2,
            document::entities::WireType::HiddenEdge => 3,
            document::entities::WireType::Isoline => 4,
            _ => 0,
        };
        wire_types[index] += 1;
        transformed += wire.has_transform as usize;
        points += wire.points.len();
    }
    let revision = if acis.revision.has_guid {
        format!(
            "{}-{}-{}-{:02X?}; end {}",
            acis.revision.major,
            acis.revision.minor1,
            acis.revision.minor2,
            acis.revision.bytes,
            acis.revision.end_marker
        )
    } else {
        "None".to_string()
    };
    let bindings = if acis.materials.is_empty() {
        "None".to_string()
    } else {
        acis.materials
            .iter()
            .map(|binding| {
                format!(
                    "{}:{}→{}",
                    binding.array_index,
                    binding.absolute_reference,
                    handle_text(binding.material_handle)
                )
            })
            .collect::<Vec<_>>()
            .join(", ")
    };
    let extra = acis.extra_acis_data.as_ref().map_or_else(
        || "None".to_string(),
        |data| {
            format!(
                "{}; {} bytes",
                if data.is_binary { "SAB" } else { "SAT" },
                data.size()
            )
        },
    );
    vec![
        PropSection {
            title: t!("Modeler Geometry").into_owned(),
            props: vec![
                ro(t!("Format").as_ref(),
                    "acis_format",
                    if acis.is_binary { "SAB" } else { "SAT" },
                ),
                ro(t!("Version").as_ref(), "acis_version", format!("{:?}", acis.version)),
                ro(t!("Data Size").as_ref(), "acis_size", format!("{} bytes", acis.size())),
                ro(t!("Revision").as_ref(), "acis_revision", revision),
                ro(t!("Material Bindings").as_ref(), "acis_materials", bindings),
                ro(t!("Extra Modeler Data").as_ref(), "acis_extra", extra),
                ro(t!("History").as_ref(), "acis_history", handle_text(history)),
            ],
        },
        PropSection {
            title: t!("Modeler Display Data").into_owned(),
            props: vec![
                ro(t!("Wireframe Cache").as_ref(),
                    "acis_wireframe",
                    yes_no(acis.wireframe_data_present),
                ),
                ro(t!("Reference Point").as_ref(),
                    "acis_wireframe_point",
                    yes_no(acis.wireframe_point_present),
                ),
                ro(t!("Isoline List").as_ref(),
                    "acis_wireframe_isolines",
                    yes_no(acis.wireframe_isoline_present),
                ),
                ro(t!("Isolines").as_ref(),
                    "acis_isolines",
                    acis.wireframe_isolines.to_string(),
                ),
                ro(t!("Wires").as_ref(),
                    "acis_wires",
                    format!(
                        "{} (unknown {}, silhouette {}, visible {}, hidden {}, isoline {}; {} points; {} transformed)",
                        wires.len(),
                        wire_types[0],
                        wire_types[1],
                        wire_types[2],
                        wire_types[3],
                        wire_types[4],
                        points,
                        transformed
                    ),
                ),
                ro(t!("View Silhouettes").as_ref(),
                    "acis_silhouettes",
                    format!(
                        "{} views; {} wires",
                        silhouettes.len(),
                        silhouettes.iter().map(|silhouette| silhouette.wires.len()).sum::<usize>()
                    ),
                ),
            ],
        },
    ]
}

pub fn position_section(prefix: &str, p: &document::types::Vector3) -> PropSection {
    let fields = match prefix {
        "rgn" => ["rgn_px", "rgn_py", "rgn_pz"],
        "bdy" => ["bdy_px", "bdy_py", "bdy_pz"],
        "srf" => ["srf_px", "srf_py", "srf_pz"],
        _ => ["s3d_px", "s3d_py", "s3d_pz"],
    };
    PropSection {
        title: t!("Geometry").into_owned(),
        props: vec![
            edit(t!("Position X").as_ref(), fields[0], p.x),
            edit(t!("Position Y").as_ref(), fields[1], p.y),
            edit(t!("Position Z").as_ref(), fields[2], p.z),
        ],
    }
}

/// MASSPROP for a region: area, perimeter and the centroid's X and Y.
pub fn region_mass_props(region: &Region) -> crate::entities::traits::MassProps {
    let (area, perimeter) = region_area_perimeter(region);
    // The centroid of the decoded loops, sampled finely in the region's own
    // plane (Green's theorem over each sampled chain); the loops close, so
    // the chains' moments sum to the region's.
    let centroid = (|| {
        let (plane, loops, true) = crate::entities::profile::profile_geometry(
            &EntityType::Region(Box::new(region.clone())),
        )?
        else {
            return None;
        };
        let unit = ocs_geom::space::Plane::orthonormal(plane.origin, plane.x_axis, plane.normal()?)?;
        let transform = ocs_geom::geom2d::Transform {
            origin: unit.project(plane.origin)?.into(),
            x_axis: unit.project_vector(plane.x_axis)?.into(),
            y_axis: unit.project_vector(plane.y_axis)?.into(),
        };
        let (mut twice_area, mut mx, mut my) = (0.0, 0.0, 0.0);
        for curve in loops.iter().flatten() {
            let points = curve.transformed(&transform)?.tessellate(64.0);
            for pair in points.windows(2) {
                let ([x0, y0], [x1, y1]) = (pair[0], pair[1]);
                let cross = x0 * y1 - x1 * y0;
                twice_area += cross;
                mx += (x0 + x1) * cross;
                my += (y0 + y1) * cross;
            }
        }
        if twice_area.abs() < 1e-12 {
            return None;
        }
        let uv = [mx / (3.0 * twice_area), my / (3.0 * twice_area)];
        let point = unit.point_at(uv);
        point.iter().all(|v| v.is_finite()).then_some(point)
    })()
    // ponytail: wire-only regions report their wires' mean point.
    .or_else(|| {
        let points: Vec<_> = region.wires.iter().flat_map(|wire| &wire.points).collect();
        let n = points.len().max(1) as f64;
        Some([
            points.iter().map(|p| p.x).sum::<f64>() / n,
            points.iter().map(|p| p.y).sum::<f64>() / n,
            points.iter().map(|p| p.z).sum::<f64>() / n,
        ])
    })
    .unwrap_or_default();
    crate::entities::traits::MassProps {
        area,
        perimeter,
        cx: centroid[0],
        cy: centroid[1],
        cz: centroid[2],
    }
}

/// Measure decoded planar curves in a unit frame, retaining legacy wire-only input.
pub fn region_area_perimeter(region: &Region) -> (f64, f64) {
    let exact = (|| {
        let (plane, loops, true) = crate::entities::profile::profile_geometry(
            &EntityType::Region(Box::new(region.clone())),
        )?
        else {
            return None;
        };
        let unit = ocs_geom::space::Plane::orthonormal(plane.origin, plane.x_axis, plane.normal()?)?;
        let transform = ocs_geom::geom2d::Transform {
            origin: unit.project(plane.origin)?.into(),
            x_axis: unit.project_vector(plane.x_axis)?.into(),
            y_axis: unit.project_vector(plane.y_axis)?.into(),
        };
        let curves = loops
            .iter()
            .flatten()
            .map(|curve| curve.transformed(&transform))
            .collect::<Option<Vec<_>>>()?;
        let area = curves
            .iter()
            .map(|curve| curve.chain_area())
            .sum::<f64>()
            .abs();
        let perimeter = curves.iter().map(|curve| curve.length()).sum::<f64>();
        (area.is_finite() && perimeter.is_finite()).then_some((area, perimeter))
    })();
    if let Some(measurements) = exact {
        return measurements;
    }
    let wires = &region.wires;
    let mut area_vector = [0.0f64; 3];
    let mut perimeter = 0.0;
    for wire in wires {
        let ring: Vec<[f64; 3]> = wire.points.iter().map(|p| [p.x, p.y, p.z]).collect();
        // Wires arrive as open chains that the region closes between them, so
        // the length is the chain's and the area vectors are summed before
        // being measured — one wire's contribution is not an area on its own.
        perimeter += polygon::chain_length(&ring);
        let piece = polygon::area_vector(&ring);
        for axis in 0..3 {
            area_vector[axis] += piece[axis];
        }
    }
    let area = (area_vector[0].powi(2) + area_vector[1].powi(2) + area_vector[2].powi(2)).sqrt();
    (area, perimeter)
}

// ── Solid3D ───────────────────────────────────────────────────────────────────

impl Grippable for Solid3D {
    fn grips(&self) -> Vec<GripDef> {
        vec![center_grip(0, dvec3(&self.reference_point()))]
    }

    fn apply_grip(&mut self, grip_id: usize, apply: GripApply) {
        if grip_id != 0 {
            return;
        }
        if let GripApply::Translate(d) = apply {
            translate_acis_entity(self, d);
        }
    }
}

impl PropertyEditable for Solid3D {
    fn geometry_properties(&self, _text_style_names: &[String]) -> Vec<PropSection> {
        let reference = self.reference_point();
        let mut sections = acis_sections(
            &self.acis_data,
            &self.wires,
            &self.silhouettes,
            self.history_handle,
        );
        sections[0]
            .props
            .insert(0, ro(t!("UID").as_ref(), "s3d_uid", self.uid.clone()));
        sections.push(position_section("s3d", &reference));
        sections
    }

    fn apply_geom_prop(&mut self, field: &str, value: &str) {
        let Some(v) = parse_prop(value, PropKind::Length) else {
            return;
        };
        let reference = self.reference_point();
        let delta = match field {
            "s3d_px" => document::types::Vector3::new(v - reference.x, 0.0, 0.0),
            "s3d_py" => document::types::Vector3::new(0.0, v - reference.y, 0.0),
            "s3d_pz" => document::types::Vector3::new(0.0, 0.0, v - reference.z),
            _ => return,
        };
        if delta != document::types::Vector3::ZERO {
            document::Entity::translate(self, delta);
        }
    }
}

// ── Region ────────────────────────────────────────────────────────────────────

impl Grippable for Region {
    fn grips(&self) -> Vec<GripDef> {
        vec![center_grip(0, dvec3(&self.reference_point()))]
    }

    fn apply_grip(&mut self, grip_id: usize, apply: GripApply) {
        if grip_id != 0 {
            return;
        }
        if let GripApply::Translate(d) = apply {
            translate_acis_entity(self, d);
        }
    }
}

impl PropertyEditable for Region {
    fn geometry_properties(&self, _text_style_names: &[String]) -> Vec<PropSection> {
        let (area, perimeter) = region_area_perimeter(self);
        vec![PropSection {
            title: t!("Geometry").into_owned(),
            props: vec![
                ro(t!("Area").as_ref(), "rgn_area", format_area(area)),
                ro(
                    t!("Perimeter").as_ref(),
                    "rgn_perimeter",
                    format_length(perimeter),
                ),
            ],
        }]
    }

    fn apply_geom_prop(&mut self, _field: &str, _value: &str) {}
}

// ── Body ──────────────────────────────────────────────────────────────────────

impl Grippable for Body {
    fn grips(&self) -> Vec<GripDef> {
        vec![center_grip(0, dvec3(&self.reference_point()))]
    }

    fn apply_grip(&mut self, grip_id: usize, apply: GripApply) {
        if grip_id != 0 {
            return;
        }
        if let GripApply::Translate(d) = apply {
            translate_acis_entity(self, d);
        }
    }
}

impl PropertyEditable for Body {
    fn geometry_properties(&self, _text_style_names: &[String]) -> Vec<PropSection> {
        let reference = self.reference_point();
        let mut sections = acis_sections(
            &self.acis_data,
            &self.wires,
            &self.silhouettes,
            self.history_handle,
        );
        sections[0]
            .props
            .insert(0, ro(t!("UID").as_ref(), "bdy_uid", self.uid.clone()));
        sections.push(position_section("bdy", &reference));
        sections
    }

    fn apply_geom_prop(&mut self, field: &str, value: &str) {
        let Some(v) = parse_prop(value, PropKind::Length) else {
            return;
        };
        let reference = self.reference_point();
        let delta = match field {
            "bdy_px" => document::types::Vector3::new(v - reference.x, 0.0, 0.0),
            "bdy_py" => document::types::Vector3::new(0.0, v - reference.y, 0.0),
            "bdy_pz" => document::types::Vector3::new(0.0, 0.0, v - reference.z),
            _ => return,
        };
        if delta != document::types::Vector3::ZERO {
            document::Entity::translate(self, delta);
        }
    }
}

pub fn embedded_name(entity: Option<&document::entities::EmbeddedEntity>) -> &'static str {
    match entity {
        Some(document::entities::EmbeddedEntity::Point(_)) => "Point",
        Some(document::entities::EmbeddedEntity::Line(_)) => "Line",
        Some(document::entities::EmbeddedEntity::Arc(_)) => "Arc",
        Some(document::entities::EmbeddedEntity::Circle(_)) => "Circle",
        Some(document::entities::EmbeddedEntity::Ellipse(_)) => "Ellipse",
        Some(document::entities::EmbeddedEntity::Spline(_)) => "Spline",
        Some(document::entities::EmbeddedEntity::LwPolyline(_)) => "Polyline",
        // A 2D / 3D polyline profile the modeler keeps as a wire body.
        Some(document::entities::EmbeddedEntity::Body { .. }) => "Polyline",
        Some(document::entities::EmbeddedEntity::Region(_)) => "Region",
        Some(document::entities::EmbeddedEntity::Ray(_)) => "Ray",
        Some(document::entities::EmbeddedEntity::XLine(_)) => "XLine",
        Some(document::entities::EmbeddedEntity::Unknown { .. }) => "Unknown",
        None => "None",
    }
}

pub fn vector_text(vector: &document::types::Vector3) -> String {
    format!("{:.6}, {:.6}, {:.6}", vector.x, vector.y, vector.z)
}

pub fn matrix_text(matrix: &[f64; 16]) -> String {
    matrix
        .chunks_exact(4)
        .map(|row| {
            format!(
                "[{:.4}, {:.4}, {:.4}, {:.4}]",
                row[0], row[1], row[2], row[3]
            )
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn sweep_options_text(options: &document::entities::SurfaceSweepOptions) -> String {
    format!(
        "draft {:.6} ({:.6}→{:.6}); twist {:.6}; scale {:.6}; align {:.6}; solid {}; flags {}/{}; align-start {}; bank {}; base {}; sweep-xform {}; path-xform {}; ref {}",
        options.draft_angle,
        options.draft_start_distance,
        options.draft_end_distance,
        options.twist_angle,
        options.scale_factor,
        options.align_angle,
        yes_no(options.is_solid),
        options.sweep_alignment_flags,
        options.path_flags,
        yes_no(options.align_start),
        yes_no(options.bank),
        yes_no(options.base_point_set),
        yes_no(options.sweep_entity_transform_computed),
        yes_no(options.path_entity_transform_computed),
        vector_text(&options.reference_vector)
    )
}

pub fn surface_construction_section(surface: &Surface) -> PropSection {
    use document::entities::SurfaceData;
    let mut props = vec![
        ro(
            t!("Kind").as_ref(),
            "srf_kind",
            format!("{:?}", surface.kind),
        ),
        ro(
            t!("Modeler Format").as_ref(),
            "srf_modeler_version",
            surface.modeler_format_version.to_string(),
        ),
        crate::entities::common::edit_factor_prop(
            t!("U Isolines").as_ref(),
            "srf_u_isolines",
            surface.u_isolines as f64,
        ),
        crate::entities::common::edit_factor_prop(
            t!("V Isolines").as_ref(),
            "srf_v_isolines",
            surface.v_isolines as f64,
        ),
    ];
    match &surface.surface_data {
        SurfaceData::Generic => {}
        SurfaceData::Plane { class_version } => {
            props.push(ro(
                t!("Class Version").as_ref(),
                "srf_class_version",
                class_version.to_string(),
            ));
        }
        SurfaceData::Extruded {
            sweep_entity,
            options,
            sweep_vector,
            sweep_transform,
        } => {
            props.extend([
                ro(
                    t!("Sweep Entity").as_ref(),
                    "srf_sweep_entity",
                    embedded_name(sweep_entity.as_ref()),
                ),
                ro(
                    t!("Sweep Vector").as_ref(),
                    "srf_sweep_vector",
                    vector_text(sweep_vector),
                ),
                ro(
                    t!("Sweep Options").as_ref(),
                    "srf_sweep_options",
                    sweep_options_text(options),
                ),
                ro(
                    t!("Sweep Transform").as_ref(),
                    "srf_sweep_transform",
                    matrix_text(sweep_transform),
                ),
                ro(
                    t!("Sweep Entity Transform").as_ref(),
                    "srf_sweep_entity_transform",
                    matrix_text(&options.sweep_entity_transform),
                ),
                ro(
                    t!("Path Entity Transform").as_ref(),
                    "srf_path_entity_transform",
                    matrix_text(&options.path_entity_transform),
                ),
            ]);
        }
        SurfaceData::Lofted {
            loft_transform,
            cross_section_entities,
            guide_entities,
            path_entity,
            plane_normal_lofting_type,
            start_draft_angle,
            end_draft_angle,
            start_draft_magnitude,
            end_draft_magnitude,
            arc_length_parameterization,
            no_twist,
            align_direction,
            simple_surfaces,
            closed_surfaces,
            solid,
            ruled_surface,
            virtual_guide,
            cross_sections,
            guide_curves,
            path_curve,
        } => {
            props.extend([
                ro(t!("Embedded Curves").as_ref(),
                    "srf_loft_embedded",
                    format!(
                        "{} cross sections; {} guides; path {}",
                        cross_section_entities.len(),
                        guide_entities.len(),
                        embedded_name(path_entity.as_ref())
                    ),
                ),
                ro(t!("Database Curves").as_ref(),
                    "srf_loft_handles",
                    format!(
                        "{} cross sections; {} guides; path {}",
                        cross_sections.len(),
                        guide_curves.len(),
                        handle_text(*path_curve)
                    ),
                ),
                ro(t!("Draft").as_ref(),
                    "srf_loft_draft",
                    format!(
                        "type {}; angle {:.6}→{:.6}; magnitude {:.6}→{:.6}",
                        plane_normal_lofting_type,
                        start_draft_angle,
                        end_draft_angle,
                        start_draft_magnitude,
                        end_draft_magnitude
                    ),
                ),
                ro(t!("Loft Flags").as_ref(),
                    "srf_loft_flags",
                    format!(
                        "arc-length {}; no-twist {}; align {}; simple {}; closed {}; solid {}; ruled {}; virtual-guide {}",
                        yes_no(*arc_length_parameterization),
                        yes_no(*no_twist),
                        yes_no(*align_direction),
                        yes_no(*simple_surfaces),
                        yes_no(*closed_surfaces),
                        yes_no(*solid),
                        yes_no(*ruled_surface),
                        yes_no(*virtual_guide)
                    ),
                ),
                ro(t!("Loft Transform").as_ref(),
                    "srf_loft_transform",
                    matrix_text(loft_transform),
                ),
            ]);
        }
        SurfaceData::Revolved {
            revolve_entity,
            class_version,
            entity_id,
            axis_point,
            axis_vector,
            revolve_angle,
            start_angle,
            entity_transform,
            draft_angle,
            draft_start_distance,
            draft_end_distance,
            twist_angle,
            solid,
            close_to_axis,
        } => {
            props.extend([
                ro(
                    t!("Revolve Entity").as_ref(),
                    "srf_revolve_entity",
                    embedded_name(revolve_entity.as_ref()),
                ),
                ro(
                    t!("Class / Entity").as_ref(),
                    "srf_revolve_ids",
                    format!("{class_version} / {entity_id}"),
                ),
                ro(
                    t!("Axis Point").as_ref(),
                    "srf_axis_point",
                    vector_text(axis_point),
                ),
                ro(
                    t!("Axis Vector").as_ref(),
                    "srf_axis_vector",
                    vector_text(axis_vector),
                ),
                ro(
                    t!("Angles").as_ref(),
                    "srf_revolve_angles",
                    format!(
                        "start {:.6}; revolve {:.6}; draft {:.6}; twist {:.6}",
                        start_angle, revolve_angle, draft_angle, twist_angle
                    ),
                ),
                ro(
                    t!("Draft Distances").as_ref(),
                    "srf_revolve_draft_distances",
                    format!("{draft_start_distance:.6}→{draft_end_distance:.6}"),
                ),
                ro(
                    t!("Revolve Flags").as_ref(),
                    "srf_revolve_flags",
                    format!(
                        "solid {}; close-to-axis {}",
                        yes_no(*solid),
                        yes_no(*close_to_axis)
                    ),
                ),
                ro(
                    t!("Entity Transform").as_ref(),
                    "srf_revolve_transform",
                    matrix_text(entity_transform),
                ),
            ]);
        }
        SurfaceData::Swept {
            class_version,
            sweep_entity,
            path_entity,
            sweep_transform,
            path_transform,
            options,
        } => {
            props.extend([
                ro(
                    t!("Class Version").as_ref(),
                    "srf_class_version",
                    class_version.to_string(),
                ),
                ro(
                    t!("Sweep / Path").as_ref(),
                    "srf_swept_entities",
                    format!(
                        "{} / {}",
                        embedded_name(sweep_entity.as_ref()),
                        embedded_name(path_entity.as_ref())
                    ),
                ),
                ro(
                    t!("Sweep Options").as_ref(),
                    "srf_sweep_options",
                    sweep_options_text(options),
                ),
                ro(
                    t!("Sweep Transform").as_ref(),
                    "srf_sweep_transform",
                    matrix_text(sweep_transform),
                ),
                ro(
                    t!("Path Transform").as_ref(),
                    "srf_path_transform",
                    matrix_text(path_transform),
                ),
                ro(
                    t!("Sweep Entity Transform").as_ref(),
                    "srf_sweep_entity_transform",
                    matrix_text(&options.sweep_entity_transform),
                ),
                ro(
                    t!("Path Entity Transform").as_ref(),
                    "srf_path_entity_transform",
                    matrix_text(&options.path_entity_transform),
                ),
            ]);
        }
        SurfaceData::Nurb {
            short_170,
            cv_hull_display,
            u_vector1,
            v_vector1,
            u_vector2,
            v_vector2,
        } => {
            props.extend([
                ro(
                    t!("NURB Version").as_ref(),
                    "srf_nurb_version",
                    short_170.to_string(),
                ),
                ro(
                    t!("CV Hull").as_ref(),
                    "srf_nurb_cv_hull",
                    yes_no(*cv_hull_display),
                ),
                ro(
                    t!("U Vector 1").as_ref(),
                    "srf_nurb_u1",
                    vector_text(u_vector1),
                ),
                ro(
                    t!("V Vector 1").as_ref(),
                    "srf_nurb_v1",
                    vector_text(v_vector1),
                ),
                ro(
                    t!("U Vector 2").as_ref(),
                    "srf_nurb_u2",
                    vector_text(u_vector2),
                ),
                ro(
                    t!("V Vector 2").as_ref(),
                    "srf_nurb_v2",
                    vector_text(v_vector2),
                ),
            ]);
        }
    }
    PropSection {
        title: t!("Surface Construction").into_owned(),
        props,
    }
}

pub fn translate_surface(surface: &mut Surface, delta: document::types::Vector3) {
    let before = surface.point_of_reference;
    document::Entity::translate(surface, delta);
    if surface.point_of_reference == before {
        surface.point_of_reference = before + delta;
    }
}

impl Grippable for Surface {
    fn grips(&self) -> Vec<GripDef> {
        vec![center_grip(0, dvec3(&self.point_of_reference))]
    }

    fn apply_grip(&mut self, grip_id: usize, apply: GripApply) {
        if grip_id != 0 {
            return;
        }
        if let GripApply::Translate(delta) = apply {
            translate_surface(
                self,
                document::types::Vector3::new(delta.x, delta.y, delta.z),
            );
        }
    }
}

impl PropertyEditable for Surface {
    fn geometry_properties(&self, _text_style_names: &[String]) -> Vec<PropSection> {
        let mut sections = acis_sections(
            &self.acis_data,
            &self.wires,
            &self.silhouettes,
            self.history_handle,
        );
        sections.push(surface_construction_section(self));
        sections.push(position_section("srf", &self.point_of_reference));
        sections
    }

    fn apply_geom_prop(&mut self, field: &str, value: &str) {
        match field {
            "srf_wireframe_type" => {
                let mut state = surface_property_state(self);
                state.isolines = !value.eq_ignore_ascii_case("Isoparms");
                write_surface_property_state(self, state);
            }
            "srf_maintain_associativity" => {
                let mut state = surface_property_state(self);
                state.maintain_associativity = value.eq_ignore_ascii_case("Yes");
                write_surface_property_state(self, state);
            }
            "srf_show_associativity" => {
                let mut state = surface_property_state(self);
                state.show_associativity = value.eq_ignore_ascii_case("Yes");
                write_surface_property_state(self, state);
            }
            "srf_u_isolines" => {
                if let Some(value) = parse_prop(value, PropKind::Factor) {
                    self.u_isolines = (value.round() as i16).max(0);
                }
            }
            "srf_v_isolines" => {
                if let Some(value) = parse_prop(value, PropKind::Factor) {
                    self.v_isolines = (value.round() as i16).max(0);
                }
            }
            _ => {
                let Some(value) = parse_prop(value, PropKind::Length) else {
                    return;
                };
                let delta = match field {
                    "srf_px" => {
                        document::types::Vector3::new(value - self.point_of_reference.x, 0.0, 0.0)
                    }
                    "srf_py" => {
                        document::types::Vector3::new(0.0, value - self.point_of_reference.y, 0.0)
                    }
                    "srf_pz" => {
                        document::types::Vector3::new(0.0, 0.0, value - self.point_of_reference.z)
                    }
                    _ => return,
                };
                if delta != document::types::Vector3::ZERO {
                    translate_surface(self, delta);
                }
            }
        }
    }
}

// ── Accessors for the Solid3D / Region / Body trio ─────────────────────────
//
// These entity types share ACIS data and a point of reference.

use document::{types::Vector3, EntityType};

pub const DISPLAY_DEFLECTION_COEFFICIENT: f64 = 2.5e-4;

/// Shared world-space chord tolerance for solid display.
pub fn display_deflection(
    header: &document::document::HeaderVariables,
    facet_res: f64,
) -> Option<f64> {
    let low = header.model_space_extents_min;
    let high = header.model_space_extents_max;
    let spans = [high.x - low.x, high.y - low.y, high.z - low.z];
    let span = spans
        .into_iter()
        .filter(|value| value.is_finite() && *value > 0.0)
        .fold(0.0, f64::max);
    if !span.is_finite() || span <= 0.0 || span > 1.0e16 {
        return None;
    }
    let resolution = if facet_res.is_finite() && facet_res > 0.0 {
        facet_res.clamp(0.01, 10.0)
    } else {
        1.0
    };
    Some((span * DISPLAY_DEFLECTION_COEFFICIENT / resolution.max(1.0).sqrt()).max(1e-9))
}

/// How much smaller than drawn each block definition appears where it is
/// placed largest, by block record: a part modelled in millimetres and
/// inserted at 0.001 into a drawing in metres has 0.001 here. The chord
/// tolerance of [`display_deflection`] is a distance in the drawing, so in
/// such a block it is that much coarser ([`placed_deflection`]).
///
/// Only blocks placed smaller than drawn are listed. One placed at its size
/// or larger, or not placed at all, keeps the drawing's tolerance: a later
/// insert at another scale then needs no new mesh, as the mesher never lets a
/// chord pass a thousandth of the body whatever it is asked for.
pub fn reduced_blocks(
    doc: &document::CadDocument,
) -> std::collections::HashMap<document::Handle, f64> {
    use std::collections::HashMap;
    let by_name: HashMap<String, document::Handle> = doc
        .block_records
        .iter()
        .map(|block| (block.name.to_uppercase(), block.handle))
        .collect();
    // What each block places, and at what scale.
    let mut placed: HashMap<document::Handle, Vec<(document::Handle, f64)>> = HashMap::new();
    let mut is_child: std::collections::HashSet<document::Handle> = Default::default();
    for entity in doc.entities() {
        let EntityType::Insert(insert) = entity else {
            continue;
        };
        let Some(&child) = by_name.get(&insert.block_name.to_uppercase()) else {
            continue;
        };
        let scale = [insert.x_scale(), insert.y_scale(), insert.z_scale()]
            .into_iter()
            .map(f64::abs)
            .fold(0.0, f64::max);
        if scale.is_finite() && scale > 0.0 {
            is_child.insert(child);
            placed.entry(insert.common.owner_handle).or_default().push((child, scale));
        }
    }
    // From the blocks nothing places (the layouts among them) down, each
    // block at the largest of its placements. A scale only ever grows here,
    // and a chain has no more links than there are blocks: a drawing whose
    // blocks place each other in a ring stops there.
    let mut largest: HashMap<document::Handle, f64> = placed
        .keys()
        .filter(|block| !is_child.contains(*block))
        .map(|block| (*block, 1.0))
        .collect();
    let mut wave: Vec<document::Handle> = largest.keys().copied().collect();
    for _ in 0..=by_name.len() {
        if wave.is_empty() {
            break;
        }
        let mut next: Vec<document::Handle> = Vec::new();
        for block in wave {
            let own = largest[&block];
            for &(child, scale) in placed.get(&block).into_iter().flatten() {
                let here = own * scale;
                if largest.get(&child).is_none_or(|had| here > *had) {
                    largest.insert(child, here);
                    next.push(child);
                }
            }
        }
        next.sort_unstable();
        next.dedup();
        wave = next;
    }
    largest.retain(|_, scale| *scale < 1.0);
    largest
}

/// The chord tolerance `deflection` inside `block`, in the block's own units
/// (see [`reduced_blocks`]).
pub fn placed_deflection(
    deflection: Option<f64>,
    reduced: &std::collections::HashMap<document::Handle, f64>,
    block: document::Handle,
) -> Option<f64> {
    let scale = reduced.get(&block).copied().unwrap_or(1.0);
    deflection.map(|chord| chord / scale)
}

/// Reference point of an ACIS-backed volume entity, if applicable. A DWG read
/// with a deferred reference point leaves `point_of_reference` at the origin;
/// `reference_point()` derives it from the body, the same point a move or
/// transform resolves first, so before/after deltas stay consistent.
pub fn point_of_reference(e: &EntityType) -> Option<Vector3> {
    match e {
        EntityType::Solid3D(s) => Some(s.reference_point()),
        EntityType::Region(r) => Some(r.reference_point()),
        EntityType::Body(b) => Some(b.reference_point()),
        EntityType::Surface(s) => Some(s.point_of_reference),
        _ => None,
    }
}

pub fn parse_acis(
    sat_fn: impl FnOnce() -> Option<SatDocument>,
    is_binary: bool,
    sab_data: &[u8],
) -> Option<SatDocument> {
    sat_fn().or_else(|| {
        (is_binary && !sab_data.is_empty())
            .then(|| SabReader::read(sab_data).ok())
            .flatten()
    })
}

/// A REGION's ACIS data as a Solidcore record.
pub fn region_record(region: &Region) -> Option<Brep> {
    acis_record(&region.acis_data)
}

/// An object's ACIS data as a document, from its text or its binary form.
pub fn acis_document(acis: &document::entities::AcisData) -> Option<SatDocument> {
    parse_acis(|| acis.parse(), acis.is_binary, &acis.sab_data)
}

/// ACIS data holding one body, read whole, as a Solidcore record (placed by its transform).
pub fn acis_record(acis: &document::entities::AcisData) -> Option<Brep> {
    let lifted = lifted_acis(acis, None)?;
    let (bodies, loss) = &*lifted;
    if !loss.is_empty() || bodies.len() != 1 {
        return None;
    }
    bodies.first().map(|body| body.brep.clone())
}

/// What [`lifted_acis`] keeps: every body of the data and what could not be read.
pub type LiftedAcis = std::sync::Arc<(Vec<ocs_solid::Lifted>, ocs_solid::Loss)>;

/// The bodies an object's ACIS data lifts to, read once per distinct data.
///
/// Lifting rebuilds every seam and pcurve through Solidcore's assembler, which for a
/// body of spline faces takes seconds; the open's mesh, the extents, the snaps and every
/// later mesh rebuild asked for the same lift again. The data alone decides the lift, so
/// it is kept by a hash of the data's bytes, up to [`LIFT_CACHE_BYTES`] of source data.
/// `sat` is the data already parsed, when the caller has it.
pub fn lifted_acis(
    acis: &document::entities::AcisData,
    sat: Option<&SatDocument>,
) -> Option<LiftedAcis> {
    use std::sync::{Arc, Mutex, OnceLock};
    /// One data's lift: computed by the first thread that asks, waited on by the others.
    type Slot = Arc<OnceLock<Option<LiftedAcis>>>;
    struct Cache {
        map: rustc_hash::FxHashMap<u64, Slot>,
        bytes: usize,
    }
    static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();

    let source_bytes = acis.sat_data.len() + acis.sab_data.len();
    if source_bytes == 0 {
        return None;
    }
    let key = acis_data_key(acis);
    let cache = CACHE.get_or_init(|| {
        Mutex::new(Cache {
            map: Default::default(),
            bytes: 0,
        })
    });
    let slot = {
        // A poisoned lock only means another thread panicked mid-insert; the map
        // itself is still a valid cache.
        let mut cache = cache.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(slot) = cache.map.get(&key) {
            Arc::clone(slot)
        } else {
            if cache.bytes + source_bytes > LIFT_CACHE_BYTES {
                cache.map.clear();
                cache.bytes = 0;
            }
            cache.bytes += source_bytes;
            let slot: Slot = Arc::default();
            cache.map.insert(key, Arc::clone(&slot));
            slot
        }
    };
    // Outside the map's lock: a lift takes seconds, and other data lift meanwhile. A
    // second ask for the same data waits here for the first lift instead of doing it again.
    slot.get_or_init(|| {
        let parsed;
        let sat = match sat {
            Some(sat) => Some(sat),
            None => {
                parsed = acis_document(acis);
                parsed.as_ref()
            }
        };
        sat.map(|sat| Arc::new(ocs_solid::lift(sat)))
    })
    .clone()
}

/// A hash of an object's ACIS data: the key under which its lift and its box are kept.
pub fn acis_data_key(acis: &document::entities::AcisData) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = rustc_hash::FxHasher::default();
    acis.is_binary.hash(&mut hasher);
    acis.sat_data.hash(&mut hasher);
    acis.sab_data.hash(&mut hasher);
    hasher.finish()
}

/// A quick box round an object's ACIS data: its vertices, placed, with no lift. Faces can
/// bulge past their vertices, so it only stands in until the body is lifted or meshed.
pub fn rough_acis_box(acis: &document::entities::AcisData) -> Option<([f64; 3], [f64; 3])> {
    ocs_solid::acis::rough_box(&acis_document(acis)?)
}

/// Source ACIS bytes whose lifts [`lifted_acis`] keeps; the cache starts over past it.
pub const LIFT_CACHE_BYTES: usize = 512 * 1024 * 1024;

#[cfg(test)]
mod tests {
    use super::*;

    /// `Surface.u/v_isolines` are raw `i16` — a file can carry 32767 and the
    /// native property editor only floors at 0 — and the counts go straight
    /// into the kernel, which draws `0..count` isolines per face. The
    /// bounded answer the rest of the product agrees on is the plugin
    /// editor's writable range, 0..=200.
    #[test]
    fn surface_isolate_counts_stay_within_the_plugin_editor_range() {
        use document::entities::{Surface, SurfaceKind};

        let mut surface = Surface::new(SurfaceKind::Extruded);
        surface.u_isolines = i16::MAX;
        surface.v_isolines = -1;
        assert_eq!(
            surface_isoline_counts(&surface),
            [200, 0],
            "a hostile surface must not hand the kernel 32767 isolines"
        );

        surface.u_isolines = 8;
        surface.v_isolines = 6;
        assert_eq!(surface_isoline_counts(&surface), [8, 6]);
    }
}
