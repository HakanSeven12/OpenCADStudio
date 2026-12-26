//! How a mesh draws shaded: its faces as a level-of-detail set with normals
//! and feature edges.

use crate::entities::mesh::*;

fn make_mesh_lod_set(
    name: String,
    color: [f32; 4],
    vertices: Vec<[f64; 3]>,
    faces: Vec<Vec<usize>>,
    shown: impl Fn(usize, usize) -> bool,
    face_colors: &[Option<[f32; 4]>],
    edge_smooth: f32,
) -> Option<crate::scene::model::mesh_model::MeshLodSet> {
    let edges = crease_edges(&vertices, &faces, shown, edge_smooth);
    let (indices, triangle_faces) = face_triangle_indices(&vertices, &faces);
    if indices.is_empty() {
        return None;
    }
    let (shown, normals, indices) = shaded_vertices(&vertices, &indices);
    let triangle_colors = triangle_faces
        .iter()
        .map(|&face| face_colors.get(face).copied().flatten())
        .collect();
    let model = super::solid3d_tess::finalize_mesh(
        name,
        shown,
        normals,
        indices,
        Vec::new(),
        triangle_colors,
        color,
        None,
    );
    let mut edge_verts = Vec::with_capacity(2 * edges.len());
    let mut edge_verts_low = Vec::with_capacity(2 * edges.len());
    for [a, b] in edges {
        append_feature_edge(&mut edge_verts, &mut edge_verts_low, &vertices, a, b);
    }
    let mut set = crate::scene::model::mesh_model::MeshLodSet::from_lods(vec![model]);
    set.edge_verts = edge_verts.into();
    set.edge_verts_low = edge_verts_low.into();
    Some(set)
}

/// Convert every standard DWG mesh family to the material-aware shaded mesh
/// pipeline. The retained wire entity carries snaps/grips only; fill, normals,
/// depth, materials and face colours live in `MeshLodSet`.
pub fn tessellate_shaded_mesh(
    entity: &document::EntityType,
    color: [f32; 4],
    edge_smooth: f32,
) -> Option<crate::scene::model::mesh_model::MeshLodSet> {
    match entity {
        document::EntityType::Mesh(mesh) => {
            let display = display_mesh(mesh);
            make_mesh_lod_set(
                mesh.common.handle.value().to_string(),
                color,
                display.vertices,
                display.faces,
                |_, _| true,
                &[],
                edge_smooth,
            )
        }
        document::EntityType::PolygonMesh(mesh) => {
            let (vertices, m, n) = polygon_mesh_display(mesh);
            if m == 0 || n == 0 || vertices.len() < m.saturating_mul(n) {
                return None;
            }
            let closed_m = mesh.is_closed_m();
            let closed_n = mesh.is_closed_n();
            let m_cells = if closed_m { m } else { m.saturating_sub(1) };
            let n_cells = if closed_n { n } else { n.saturating_sub(1) };
            let mut faces = Vec::with_capacity(m_cells.saturating_mul(n_cells));
            for i in 0..m_cells {
                for j in 0..n_cells {
                    faces.push(vec![
                        i * n + j,
                        ((i + 1) % m) * n + j,
                        ((i + 1) % m) * n + (j + 1) % n,
                        i * n + (j + 1) % n,
                    ]);
                }
            }
            make_mesh_lod_set(
                mesh.common.handle.value().to_string(),
                color,
                vertices,
                faces,
                |_, _| true,
                &[],
                edge_smooth,
            )
        }
        document::EntityType::PolyfaceMesh(mesh) => {
            let vertices: Vec<[f64; 3]> = mesh
                .vertices
                .iter()
                .map(|vertex| [vertex.location.x, vertex.location.y, vertex.location.z])
                .collect();
            let mut faces = Vec::new();
            let mut face_colors = Vec::new();
            let mut shown = Vec::new();
            for face in &mesh.faces {
                let raw = [face.index1, face.index2, face.index3, face.index4];
                let indices: Vec<usize> = raw
                    .iter()
                    .filter(|&&index| index != 0)
                    .filter_map(|&index| (index.unsigned_abs() as usize).checked_sub(1))
                    .filter(|&index| index < vertices.len())
                    .collect();
                if indices.len() < 3 {
                    continue;
                }
                faces.push(indices);
                shown.push(raw.map(|index| index > 0));
                face_colors.push(
                    face.color
                        .as_ref()
                        .map(crate::display::tess_util::aci_to_rgba),
                );
            }
            make_mesh_lod_set(
                mesh.common.handle.value().to_string(),
                color,
                vertices,
                faces,
                |face, corner| shown[face][corner],
                &face_colors,
                edge_smooth,
            )
        }
        _ => None,
    }
}
