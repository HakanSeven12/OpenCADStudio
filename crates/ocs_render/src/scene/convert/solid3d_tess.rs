use document::entities::acis::SatDocument;
use document::entities::{Body, Region, Solid3D, Surface};
use ocs_solid::model::Brep;

use crate::scene::model::mesh_model::{MeshLodSet, MeshModel};
pub use crate::entities::solid3d::{acis_document, acis_record, parse_acis};
pub use crate::entities::solid3d::region_record;
use document::EntityType;

fn tessellate_acis(
    sat: &SatDocument,
    name: String,
    color: [f32; 4],
    facet_res: f64,
    chordal_deflection: Option<f64>,
    isolines: [usize; 2],
    planar_isolines: Option<bool>,
) -> Option<MeshLodSet> {
    crate::scene::convert::acis_kernel::tessellate_sat(
        sat,
        name,
        color,
        facet_res,
        chordal_deflection,
        isolines,
        planar_isolines,
    )
}

/// A 3DSOLID's ACIS data as a Solidcore record.
pub fn solid_record(solid: &Solid3D) -> Option<Brep> {
    acis_record(&solid.acis_data)
}

/// A SURFACE's ACIS data as a Solidcore record.
pub fn surface_record(surface: &Surface) -> Option<Brep> {
    acis_record(&surface.acis_data)
}

fn remap_acis_material_bindings(set: &mut MeshLodSet, acis: &document::entities::AcisData) {
    for lod in &mut set.lods {
        for handle in lod.triangle_material_handles.iter_mut().flatten() {
            let reference = handle.value() as i32;
            if let Some(material_handle) = acis.materials.iter().find_map(|binding| {
                (binding.absolute_reference == reference || binding.array_index == reference)
                    .then_some(binding.material_handle)
                    .flatten()
            }) {
                *handle = material_handle;
            }
        }
    }
}

/// How finely the faces of a body are meshed, and which isolines they show.
struct MeshDetail {
    facet_res: f64,
    chordal_deflection: Option<f64>,
    isolines: [usize; 2],
    planar_isolines: Option<bool>,
}

fn finish(
    sat: SatDocument,
    name: String,
    color: [f32; 4],
    detail: MeshDetail,
    acis: &document::entities::AcisData,
) -> Option<MeshLodSet> {
    let MeshDetail { facet_res, chordal_deflection, isolines, planar_isolines } = detail;
    // The lift is shared with the extents, the snaps and later mesh rebuilds.
    let mut set = match crate::entities::solid3d::lifted_acis(acis, Some(&sat)) {
        Some(lifted) => crate::scene::convert::acis_kernel::tessellate_lifted(
            &sat,
            &lifted.0,
            &lifted.1,
            name,
            color,
            facet_res,
            chordal_deflection,
            isolines,
            planar_isolines,
        )?,
        None => tessellate_acis(
            &sat,
            name,
            color,
            facet_res,
            chordal_deflection,
            isolines,
            planar_isolines,
        )?,
    };
    remap_acis_material_bindings(&mut set, acis);
    Some(set)
}

pub fn tessellate_region(
    region: &Region,
    color: [f32; 4],
    facet_res: f64,
    chordal_deflection: Option<f64>,
    isolines: usize,
) -> Option<MeshLodSet> {
    let sat = parse_acis(
        || region.parse_sat(),
        region.acis_data.is_binary,
        &region.acis_data.sab_data,
    )?;
    finish(
        sat,
        region.common.handle.value().to_string(),
        color,
        MeshDetail {
            facet_res,
            chordal_deflection,
            isolines: [isolines; 2],
            planar_isolines: None,
        },
        &region.acis_data,
    )
}

pub fn tessellate_body(
    body: &Body,
    color: [f32; 4],
    facet_res: f64,
    chordal_deflection: Option<f64>,
    isolines: usize,
) -> Option<MeshLodSet> {
    let sat = parse_acis(
        || body.parse_sat(),
        body.acis_data.is_binary,
        &body.acis_data.sab_data,
    )?;
    finish(
        sat,
        body.common.handle.value().to_string(),
        color,
        MeshDetail {
            facet_res,
            chordal_deflection,
            isolines: [isolines; 2],
            planar_isolines: None,
        },
        &body.acis_data,
    )
}

pub fn tessellate_surface(
    surface: &document::entities::Surface,
    color: [f32; 4],
    facet_res: f64,
    chordal_deflection: Option<f64>,
    isolines: [usize; 2],
    planar_isolines: bool,
) -> Option<MeshLodSet> {
    let sat = parse_acis(
        || surface.parse_sat(),
        surface.acis_data.is_binary,
        &surface.acis_data.sab_data,
    )?;
    finish(
        sat,
        surface.common.handle.value().to_string(),
        color,
        MeshDetail {
            facet_res,
            chordal_deflection,
            isolines,
            planar_isolines: Some(planar_isolines),
        },
        &surface.acis_data,
    )
}

pub fn tessellate_solid3d(
    solid: &Solid3D,
    color: [f32; 4],
    facet_res: f64,
    chordal_deflection: Option<f64>,
    isolines: usize,
) -> Option<MeshLodSet> {
    let sat = parse_acis(
        || solid.parse_sat(),
        solid.acis_data.is_binary,
        &solid.acis_data.sab_data,
    )?;
    finish(
        sat,
        solid.common.handle.value().to_string(),
        color,
        MeshDetail {
            facet_res,
            chordal_deflection,
            isolines: [isolines; 2],
            planar_isolines: None,
        },
        &solid.acis_data,
    )
}

pub fn finalize_mesh(
    name: String,
    verts: Vec<[f64; 3]>,
    normals: Vec<[f32; 3]>,
    indices: Vec<u32>,
    triangle_material_handles: Vec<Option<document::Handle>>,
    triangle_colors: Vec<Option<[f32; 4]>>,
    color: [f32; 4],
) -> MeshModel {
    let mut verts_high = Vec::with_capacity(verts.len());
    let mut verts_low = Vec::with_capacity(verts.len());
    for [x, y, z] in verts {
        let high = [x as f32, y as f32, z as f32];
        verts_high.push(high);
        verts_low.push([
            (x - high[0] as f64) as f32,
            (y - high[1] as f64) as f32,
            (z - high[2] as f64) as f32,
        ]);
    }
    MeshModel {
        name,
        verts: verts_high,
        verts_low,
        normals,
        indices,
        triangle_material_handles,
        triangle_colors,
        color,
        selected: false,
    }
}

/// Build material-aware shaded geometry for every standard 3-D solid/surface
/// and mesh family, returning `None` when decoded geometry is unusable.
pub fn tessellate_volume(
    e: &EntityType,
    color: [f32; 4],
    facet_res: f64,
    chordal_deflection: Option<f64>,
    isolines: usize,
    edge_smooth: f32,
) -> Option<MeshLodSet> {
    match e {
        EntityType::Solid3D(s) => {
            tessellate_solid3d(s, color, facet_res, chordal_deflection, isolines)
        }
        EntityType::Region(r) => {
            tessellate_region(r, color, facet_res, chordal_deflection, isolines)
        }
        EntityType::Body(b) => {
            tessellate_body(b, color, facet_res, chordal_deflection, isolines)
        }
        EntityType::Surface(s) => tessellate_surface(
            s,
            color,
            facet_res,
            chordal_deflection,
            crate::entities::solid3d::surface_isoline_counts(s),
            crate::entities::solid3d::surface_property_state(s).isolines,
        ),
        EntityType::Mesh(_) | EntityType::PolygonMesh(_) | EntityType::PolyfaceMesh(_) => {
            crate::scene::convert::mesh_tess::tessellate_shaded_mesh(e, color, edge_smooth)
        }
        _ => None,
    }
}
