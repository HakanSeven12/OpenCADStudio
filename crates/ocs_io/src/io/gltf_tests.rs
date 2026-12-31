//! glTF files as programs write them: scene trees, the binary container,
//! indexed corners, and files that are damaged.

use super::parse_gltf;
use document::entities::mesh::Mesh;
use serde_json::{json, Value};

fn bytes_of(floats: &[f32]) -> Vec<u8> {
    floats.iter().flat_map(|value| value.to_le_bytes()).collect()
}

fn data_uri(data: &[u8]) -> String {
    use base64::Engine as _;
    format!("data:application/octet-stream;base64,{}", base64::engine::general_purpose::STANDARD.encode(data))
}

/// A right triangle with legs of 1 along the file's x and y, and `nodes`.
fn file(nodes: Value) -> Value {
    let data = bytes_of(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0]);
    json!({
        "asset": {"version": "2.0"},
        "nodes": nodes,
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0}}]}],
        "accessors": [{"bufferView": 0, "count": 3, "type": "VEC3", "componentType": 5126}],
        "bufferViews": [{"buffer": 0, "byteLength": data.len()}],
        "buffers": [{"byteLength": data.len(), "uri": data_uri(&data)}],
    })
}

fn read(file: &Value, scale: f64) -> Option<Vec<Mesh>> {
    parse_gltf(file.to_string().as_bytes(), None, scale)
}

/// The corners of a mesh, rounded to a millionth.
fn corners(mesh: &Mesh) -> Vec<[f64; 3]> {
    let round = |v: f64| (v * 1e6).round() / 1e6 + 0.0;
    mesh.vertices.iter().map(|v| [v.x, v.y, v.z].map(round)).collect()
}

/// A child is placed in its parent's frame: turned and scaled with it, then
/// moved. The drawing has the file's y up and its metres in drawing units.
#[test]
fn a_child_node_is_placed_by_its_parents() {
    let half = std::f64::consts::FRAC_1_SQRT_2;
    let tree = file(json!([
        // A quarter turn about the file's z, twice the size, 10 along x.
        {"children": [1], "translation": [10, 0, 0], "rotation": [0, 0, half, half], "scale": [2, 2, 2]},
        {"mesh": 0, "translation": [3, 0, 0]},
    ]));
    let meshes = read(&tree, 1000.0).expect("one placed mesh");
    assert_eq!(meshes.len(), 1);
    // (3,0,0) (4,0,0) (3,1,0) -> times 2, turned: (0,6) (0,8) (-2,6), plus 10.
    assert_eq!(
        corners(&meshes[0]),
        [[10_000.0, 0.0, 6_000.0], [10_000.0, 0.0, 8_000.0], [8_000.0, 0.0, 6_000.0]]
    );
}

/// A node's matrix is written column by column.
#[test]
fn a_node_matrix_places_its_mesh() {
    let placed = file(json!([{"mesh": 0, "matrix": [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 5, 6, 7, 1]}]));
    let meshes = read(&placed, 1.0).expect("a mesh");
    assert_eq!(corners(&meshes[0]), [[5.0, -7.0, 6.0], [6.0, -7.0, 6.0], [5.0, -7.0, 7.0]]);
}

/// Only the file's own scene comes in; without a scene every root node does,
/// and a mesh two nodes use comes in twice.
#[test]
fn the_named_scene_says_which_nodes_come_in() {
    let mut two = file(json!([{"mesh": 0}, {"mesh": 0, "translation": [5, 0, 0]}]));
    assert_eq!(read(&two, 1.0).expect("both").len(), 2);
    two["scenes"] = json!([{"nodes": [0]}, {"nodes": [1]}]);
    two["scene"] = json!(1);
    let meshes = read(&two, 1.0).expect("the second scene");
    assert_eq!((meshes.len(), corners(&meshes[0])[0]), (1, [5.0, 0.0, 0.0]));
    two["scene"] = json!(0);
    assert_eq!(corners(&read(&two, 1.0).expect("the first scene")[0])[0], [0.0; 3]);
}

/// Two triangles by index share two corners and one edge.
#[test]
fn indexed_triangles_share_their_corners() {
    let mut data = bytes_of(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0, 0.0]);
    data.extend([0, 1, 2, 0, 2, 3]);
    let mut square = file(json!([{"mesh": 0}]));
    square["buffers"] = json!([{"byteLength": data.len(), "uri": data_uri(&data)}]);
    square["bufferViews"] = json!([
        {"buffer": 0, "byteLength": 48},
        {"buffer": 0, "byteOffset": 48, "byteLength": 6},
    ]);
    square["accessors"] = json!([
        {"bufferView": 0, "count": 4, "type": "VEC3", "componentType": 5126},
        {"bufferView": 1, "count": 6, "type": "SCALAR", "componentType": 5121},
    ]);
    square["meshes"][0]["primitives"][0]["indices"] = json!(1);
    let mesh = read(&square, 1.0).expect("a square").remove(0);
    assert_eq!((mesh.vertices.len(), mesh.faces.len(), mesh.edges.len()), (4, 2, 5));

    // An index past the corners drops its triangle, not the mesh.
    data[53] = 9;
    square["buffers"][0]["uri"] = json!(data_uri(&data));
    assert_eq!(read(&square, 1.0).expect("the other triangle")[0].faces.len(), 1);
    // A triangle that names a corner twice has no face.
    data[48..].copy_from_slice(&[0, 1, 2, 3, 3, 0]);
    square["buffers"][0]["uri"] = json!(data_uri(&data));
    assert_eq!(read(&square, 1.0).expect("the first triangle")[0].faces.len(), 1);
}

/// Corners stored among other data, a normal after each point.
#[test]
fn interleaved_corners_are_read_by_their_stride() {
    let point = |x: f32, y: f32| [x, y, 0.0, 9.0, 9.0, 9.0];
    let data = bytes_of(&[point(0.0, 0.0), point(1.0, 0.0), point(0.0, 1.0)].concat());
    let mut mixed = file(json!([{"mesh": 0}]));
    mixed["buffers"] = json!([{"byteLength": data.len(), "uri": data_uri(&data)}]);
    mixed["bufferViews"] = json!([{"buffer": 0, "byteLength": data.len(), "byteStride": 24}]);
    assert_eq!(
        corners(&read(&mixed, 1.0).expect("a mesh")[0]),
        [[0.0; 3], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]]
    );
}

/// A GLB: a 12-byte header, then the JSON and the binary chunk, each with its
/// length and type before it.
fn glb(json: &str, bin: &[u8]) -> Vec<u8> {
    let mut json = json.as_bytes().to_vec();
    json.resize(json.len().next_multiple_of(4), b' ');
    let total = 12 + 8 + json.len() + 8 + bin.len();
    let word = |n: usize| (n as u32).to_le_bytes();
    [
        &b"glTF"[..],
        &word(2),
        &word(total),
        &word(json.len()),
        b"JSON",
        &json,
        &word(bin.len()),
        b"BIN\0",
        bin,
    ]
    .concat()
}

#[test]
fn a_binary_file_reads_its_own_chunk() {
    let data = bytes_of(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0]);
    let mut text = file(json!([{"mesh": 0}]));
    text["buffers"] = json!([{"byteLength": data.len()}]);
    let binary = glb(&text.to_string(), &data);
    let meshes = parse_gltf(&binary, None, 1.0).expect("a mesh");
    assert_eq!(corners(&meshes[0]), [[0.0; 3], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]]);
    // Cut off anywhere it reads as nothing, and never past its end.
    for length in 0..binary.len() {
        assert!(parse_gltf(&binary[..length], None, 1.0).is_none(), "{length} bytes");
    }
}

/// A buffer of its own beside the file, found from the file's folder only.
#[test]
fn a_buffer_beside_the_file_is_read_from_its_folder() {
    let dir = std::env::temp_dir().join(format!("ocs-gltf-beside-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("part.bin"), bytes_of(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0])).unwrap();
    let mut beside = file(json!([{"mesh": 0}]));
    beside["buffers"] = json!([{"byteLength": 36, "uri": "part.bin"}]);
    let text = beside.to_string();
    let found = parse_gltf(text.as_bytes(), Some(&dir), 1.0);
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(found.expect("a mesh")[0].faces.len(), 1);
    assert!(parse_gltf(text.as_bytes(), None, 1.0).is_none());
}

/// What the importer does not read gives no mesh, and what cannot be true
/// ends there: points and lines, compressed corners, nodes in a ring,
/// references to nothing.
#[test]
fn a_file_without_readable_triangles_gives_nothing() {
    let one = || file(json!([{"mesh": 0}]));
    assert!(read(&one(), 1.0).is_some());
    let changed = |change: &dyn Fn(&mut Value)| {
        let mut file = one();
        change(&mut file);
        read(&file, 1.0).is_none()
    };
    type Change<'a> = &'a dyn Fn(&mut Value);
    let checks: [(&str, Change); 11] = [
        ("lines", &|f| f["meshes"][0]["primitives"][0]["mode"] = json!(1)),
        ("compressed", &|f| {
            f["meshes"][0]["primitives"][0]["extensions"] = json!({"KHR_draco_mesh_compression": {"bufferView": 0}});
        }),
        ("no such mesh", &|f| f["nodes"][0]["mesh"] = json!(4)),
        ("no such accessor", &|f| f["meshes"][0]["primitives"][0]["attributes"]["POSITION"] = json!(4)),
        ("no such indices", &|f| f["meshes"][0]["primitives"][0]["indices"] = json!(4)),
        ("two numbers a corner", &|f| f["accessors"][0]["type"] = json!("VEC2")),
        ("one number a corner", &|f| f["accessors"][0]["type"] = json!("SCALAR")),
        ("no such number type", &|f| f["accessors"][0]["componentType"] = json!(5124)),
        ("more corners than bytes", &|f| f["accessors"][0]["count"] = json!(4)),
        ("a buffer that is no base64", &|f| f["buffers"][0]["uri"] = json!("data:;base64,?")),
        ("an empty scene", &|f| f["scenes"] = json!([{"nodes": []}])),
    ];
    for (name, change) in checks {
        assert!(changed(change), "{name}");
    }
    assert!(parse_gltf(b"no json", None, 1.0).is_none());

    // Two nodes that hold each other: every pass through the ring places the
    // mesh again, and the walk ends.
    let mut ring = file(json!([{"mesh": 0, "children": [1]}, {"children": [0]}]));
    ring["scenes"] = json!([{"nodes": [0]}]);
    assert!(read(&ring, 1.0).is_some_and(|meshes| meshes.len() < 100));
}
