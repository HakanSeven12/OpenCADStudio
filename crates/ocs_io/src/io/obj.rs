// Wavefront OBJ mesh importer.
//
// Each OBJ object (`o`) becomes one MESH entity holding its own vertices and
// its polygons as they are in the file, so the drawing keeps, snaps, saves
// and plots it like any other MESH.

use document::entities::mesh::{Mesh, MeshFace};
use document::types::Vector3;

/// IMPORTOBJ's reader for `path`: glTF/GLB by extension (its metres to the
/// drawing's `drawing_mm`, external buffers from `dir`), OBJ otherwise.
pub fn parse_mesh_file(
    path: &std::path::Path,
    bytes: &[u8],
    dir: Option<&std::path::Path>,
    drawing_mm: Option<f64>,
) -> Option<Vec<Mesh>> {
    let ext = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase());
    if matches!(ext.as_deref(), Some("gltf" | "glb")) {
        let scale = drawing_mm.filter(|mm| *mm > 0.0).map_or(1.0, |mm| 1000.0 / mm);
        return super::gltf::parse_gltf(bytes, dir, scale);
    }
    parse_obj(&String::from_utf8_lossy(bytes))
}

/// Parse OBJ text into one MESH per object.
/// Returns `None` if the file has no usable geometry.
pub fn parse_obj(src: &str) -> Option<Vec<Mesh>> {
    // A vertex that cannot be read keeps its place: faces count the `v` lines.
    let mut positions: Vec<Option<Vector3>> = Vec::new();
    // Each object's faces as file vertex indices.
    let mut objects: Vec<Vec<Vec<usize>>> = vec![Vec::new()];

    // A backslash at the end of a line continues it on the next.
    let src = src.replace("\\\r\n", " ").replace("\\\n", " ");
    for line in src.lines() {
        // A comment runs to the end of the line, also behind a statement.
        let line = line.split('#').next().unwrap_or("");
        let mut parts = line.split_whitespace();
        match parts.next().unwrap_or("") {
            "v" => {
                let mut number = || parts.next()?.parse::<f64>().ok().filter(|v| v.is_finite());
                let (x, y, z) = (number(), number(), number());
                // OBJ is Y-up right-handed; OpenCADStudio's world is Z-up.
                // Rotate +90° about X so OBJ Y→world Z (up): (x, y, z) → (x, -z, y).
                positions.push(x.zip(y).zip(z).map(|((x, y), z)| Vector3::new(x, -z, y)));
            }
            // An object with no faces yet is simply continued.
            "o" if objects.last().is_some_and(|faces| !faces.is_empty()) => {
                objects.push(Vec::new());
            }
            "f" => {
                // Vertex descriptors "v", "v/vt", "v/vt/vn", "v//vn"; negative
                // indices count back from the vertices read so far.
                let face: Option<Vec<usize>> = parts
                    .map(|token| {
                        let index: i64 = token.split('/').next()?.parse().ok()?;
                        let index = if index < 0 {
                            positions.len() as i64 + index
                        } else {
                            index - 1
                        };
                        usize::try_from(index)
                            .ok()
                            .filter(|&index| positions.get(index).is_some_and(Option::is_some))
                    })
                    .collect();
                if let Some(mut face) = face {
                    face.dedup();
                    if face.len() > 1 && face.first() == face.last() {
                        face.pop();
                    }
                    if face.len() >= 3 {
                        objects.last_mut()?.push(face);
                    }
                }
            }
            _ => {}
        }
    }

    let meshes: Vec<Mesh> = objects
        .into_iter()
        .filter(|faces| !faces.is_empty())
        .map(|faces| {
            // Each mesh keeps only the vertices its faces use.
            let mut local = std::collections::HashMap::new();
            let mut mesh = Mesh::new();
            for face in faces {
                let indices = face
                    .into_iter()
                    .filter_map(|index| {
                        let position = positions[index]?;
                        Some(
                            *local
                                .entry(index)
                                .or_insert_with(|| mesh.add_vertex(position)),
                        )
                    })
                    .collect();
                mesh.add_face(MeshFace::new(indices));
            }
            mesh.compute_edges();
            mesh
        })
        .collect();
    (!meshes.is_empty()).then_some(meshes)
}

#[cfg(test)]
mod tests {
    use super::parse_obj;

    #[test]
    fn each_object_becomes_a_mesh_of_its_own_polygons() {
        let src = "v 0 0 0\nv 1 0 0\nv 1 0 -1\nv 0 0 -1\nv 0 1 0\n\
                   o Floor\nf 1//1 2//1 3//1 4//1\no Roof\nf -5 -4 -1\n";
        let meshes = parse_obj(src).unwrap();
        assert_eq!(meshes.len(), 2);
        let floor = &meshes[0];
        assert_eq!(floor.vertices.len(), 4);
        assert_eq!(floor.faces[0].vertices, vec![0, 1, 2, 3]);
        // OBJ Y-up lands as world Z-up.
        assert_eq!(floor.vertices[2].y, 1.0);
        let roof = &meshes[1];
        assert_eq!(roof.vertices.len(), 3);
        assert_eq!(roof.vertices[2].z, 1.0);
    }

    #[test]
    fn a_comment_behind_a_statement_is_no_part_of_it() {
        let src = "# box\nv 0 0 0 # origin\nv 1 0 0\nv 1 1 0\nf 1 2 3 # front\nf 3 2 1#back\n#f 1 2 3\n";
        let meshes = parse_obj(src).unwrap();
        assert_eq!(meshes[0].faces.len(), 2);
        assert_eq!(meshes[0].faces[1].vertices.len(), 3);
    }

    /// Long faces are often written over several lines.
    #[test]
    fn a_line_ending_in_a_backslash_goes_on_with_the_next() {
        for end in ["\n", "\r\n"] {
            let src = [
                "v 0 0 0", "v 1 0 \\", "0", "v 1 1 0", "v 0 1 0", "f 1 2 \\", "3 4", "",
            ];
            let meshes = parse_obj(&src.join(end)).unwrap();
            assert_eq!(meshes[0].faces.len(), 1);
            assert_eq!(meshes[0].faces[0].vertices, [0, 1, 2, 3]);
        }
    }

    #[test]
    fn non_finite_and_malformed_vertices_are_rejected_strictly() {
        let src = "v NaN 1 2\nv inf 1 2\nv -inf 1 2\nv bad 1 2 3\nf 1 2 3\n";
        assert!(parse_obj(src).is_none());
    }

    /// Faces name vertices by the number of their `v` line, so one that
    /// cannot be read must not shift the ones after it.
    #[test]
    fn a_vertex_that_cannot_be_read_does_not_shift_the_others() {
        let src = "v 0 0 0\nv nan 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\n\
                   f 1 3 4\nf -5 -2 -1\nf 1 2 3\n";
        let meshes = parse_obj(src).unwrap();
        // The face on the unreadable vertex is left out.
        let faces: Vec<Vec<[f64; 3]>> = meshes[0]
            .faces
            .iter()
            .map(|face| {
                let at = |&v: &usize| &meshes[0].vertices[v];
                face.vertices
                    .iter()
                    .map(at)
                    .map(|v| [v.x, v.y, v.z])
                    .collect()
            })
            .collect();
        let (a, b) = ([0.0, 0.0, 0.0], [1.0, 0.0, 1.0]);
        assert_eq!(
            faces,
            [vec![a, [1.0, 0.0, 0.0], b], vec![a, b, [0.0, 0.0, 1.0]]]
        );
    }
}
