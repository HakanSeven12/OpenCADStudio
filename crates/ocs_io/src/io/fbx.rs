// FBX export — the drawing's 3D meshes as a binary FBX 7.4 file for
// visualisation tools. Each mesh becomes one model with its own geometry,
// parented to a Null node named after its layer; meshes of the same display
// colour share one material named `R_G_B`. Coordinates keep the drawing's Z-up
// axes and the unit scale says how many centimetres one drawing unit is.
//
// Binary layout (version 7400): a 27-byte header, then node records. A record
// is its end offset, property count and property byte length (u32 each), its
// name (u8 length + bytes), the properties, its child records, and a 13-byte
// null record closing the child list. The top level ends with a null record
// and the fixed footer readers check.

use crate::display::mesh_model::MeshModel;

const VERSION: u32 = 7400;
const HEADER: &[u8] = b"Kaydara FBX Binary  \x00\x1a\x00";
const FILE_ID: [u8; 16] = [
    0x28, 0xb3, 0x2a, 0xeb, 0xb6, 0x24, 0xcc, 0xc2, 0xbf, 0xc8, 0xb0, 0x2a, 0xa9, 0x2b, 0xfc, 0xf1,
];
const CREATION_TIME: &str = "1970-01-01 10:00:00:000";
const FOOTER_ID: [u8; 16] = [
    0xfa, 0xbc, 0xab, 0x09, 0xd0, 0xc8, 0xd4, 0x66, 0xb1, 0x76, 0xfb, 0x83, 0x1c, 0xf7, 0x26, 0x7e,
];
const FOOTER_MAGIC: [u8; 16] = [
    0xf8, 0x5a, 0x8c, 0x6a, 0xde, 0xf5, 0xd9, 0x7e, 0xec, 0xe9, 0x0c, 0xe3, 0x75, 0x8f, 0x29, 0x0b,
];

enum Prop {
    Bool(bool),
    I32(i32),
    I64(i64),
    F64(f64),
    Str(String),
    Raw(Vec<u8>),
    I32s(Vec<i32>),
    F64s(Vec<f64>),
}

struct Node {
    name: &'static str,
    props: Vec<Prop>,
    children: Vec<Node>,
}

fn node(name: &'static str, props: Vec<Prop>, children: Vec<Node>) -> Node {
    Node {
        name,
        props,
        children,
    }
}

fn s(value: &str) -> Prop {
    Prop::Str(value.to_string())
}

/// `P: name, type, label, flags, values…` inside a Properties70 block.
fn p(name: &str, kind: &str, label: &str, values: Vec<Prop>) -> Node {
    let mut props = vec![s(name), s(kind), s(label), s("")];
    props.extend(values);
    node("P", props, Vec::new())
}

fn write_prop(out: &mut Vec<u8>, prop: &Prop) {
    let array = |out: &mut Vec<u8>, code: u8, count: usize, bytes: Vec<u8>| {
        out.push(code);
        out.extend((count as u32).to_le_bytes());
        out.extend(0u32.to_le_bytes());
        out.extend((bytes.len() as u32).to_le_bytes());
        out.extend(bytes);
    };
    match prop {
        Prop::Bool(value) => out.extend([b'C', u8::from(*value)]),
        Prop::I32(value) => {
            out.push(b'I');
            out.extend(value.to_le_bytes());
        }
        Prop::I64(value) => {
            out.push(b'L');
            out.extend(value.to_le_bytes());
        }
        Prop::F64(value) => {
            out.push(b'D');
            out.extend(value.to_le_bytes());
        }
        Prop::Str(value) => {
            out.push(b'S');
            out.extend((value.len() as u32).to_le_bytes());
            out.extend(value.as_bytes());
        }
        Prop::Raw(value) => {
            out.push(b'R');
            out.extend((value.len() as u32).to_le_bytes());
            out.extend(value);
        }
        Prop::I32s(values) => array(
            out,
            b'i',
            values.len(),
            values.iter().flat_map(|v| v.to_le_bytes()).collect(),
        ),
        Prop::F64s(values) => array(
            out,
            b'd',
            values.len(),
            values.iter().flat_map(|v| v.to_le_bytes()).collect(),
        ),
    }
}

fn write_node(out: &mut Vec<u8>, node: &Node) {
    let start = out.len();
    out.extend([0u8; 12]);
    out.push(node.name.len() as u8);
    out.extend(node.name.as_bytes());
    let props_start = out.len();
    for prop in &node.props {
        write_prop(out, prop);
    }
    let props_len = (out.len() - props_start) as u32;
    if !node.children.is_empty() || node.props.is_empty() {
        for child in &node.children {
            write_node(out, child);
        }
        out.extend([0u8; 13]);
    }
    let end = out.len() as u32;
    out[start..start + 4].copy_from_slice(&end.to_le_bytes());
    out[start + 4..start + 8].copy_from_slice(&(node.props.len() as u32).to_le_bytes());
    out[start + 8..start + 12].copy_from_slice(&props_len.to_le_bytes());
}

/// One mesh to export: its model name (unique in the file) and its layer.
pub struct FbxMesh<'a> {
    pub mesh: &'a MeshModel,
    pub name: String,
    pub layer: String,
}

/// The corner indices of a mesh's triangles as polygons, and the flat normal of
/// each corner. Triangles without an area are left out.
fn polygons_and_normals(mesh: &MeshModel, points: &[[f64; 3]]) -> (Vec<i32>, Vec<f64>) {
    let mut polygon_indices = Vec::with_capacity(mesh.indices.len());
    let mut normals = Vec::with_capacity(mesh.indices.len() * 3);
    for triangle in mesh.indices.as_chunks::<3>().0 {
        if triangle.iter().any(|&k| k as usize >= points.len()) {
            continue;
        }
        let [a, b, c] = triangle.map(|k| points[k as usize]);
        let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let ac = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let n = [
            ab[1] * ac[2] - ab[2] * ac[1],
            ab[2] * ac[0] - ab[0] * ac[2],
            ab[0] * ac[1] - ab[1] * ac[0],
        ];
        let length = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        if length <= 0.0 {
            continue;
        }
        // The last corner of a polygon is stored as its bitwise complement.
        polygon_indices.extend([
            triangle[0] as i32,
            triangle[1] as i32,
            !(triangle[2] as i32),
        ]);
        for _ in 0..3 {
            normals.extend(n.map(|value| value / length));
        }
    }
    (polygon_indices, normals)
}

/// Geometry and model of one mesh, with the connections that place them under
/// `parent_id` and give them `material_id`. `None` for a mesh without triangles.
fn mesh_nodes(
    mesh: &MeshModel,
    index: usize,
    name: &str,
    parent_id: i64,
    material_id: i64,
) -> Option<([Node; 2], [Node; 3])> {
    let points: Vec<[f64; 3]> = mesh
        .verts
        .iter()
        .enumerate()
        .map(|(k, high)| {
            let low = mesh.verts_low.get(k).copied().unwrap_or([0.0; 3]);
            std::array::from_fn(|axis| high[axis] as f64 + low[axis] as f64)
        })
        .collect();
    let (polygon_indices, normals) = polygons_and_normals(mesh, &points);
    if polygon_indices.is_empty() {
        return None;
    }
    let geometry_id = MESH_IDS + index as i64 * 2;
    let model_id = geometry_id + 1;
    let geometry = node(
        "Geometry",
        vec![
            Prop::I64(geometry_id),
            s(&format!("{name}\x00\x01Geometry")),
            s("Mesh"),
        ],
        vec![
            node("Vertices", vec![Prop::F64s(points.concat())], Vec::new()),
            node(
                "PolygonVertexIndex",
                vec![Prop::I32s(polygon_indices)],
                Vec::new(),
            ),
            node("GeometryVersion", vec![Prop::I32(124)], Vec::new()),
            node(
                "LayerElementNormal",
                vec![Prop::I32(0)],
                vec![
                    node("Version", vec![Prop::I32(101)], Vec::new()),
                    node("Name", vec![s("")], Vec::new()),
                    node(
                        "MappingInformationType",
                        vec![s("ByPolygonVertex")],
                        Vec::new(),
                    ),
                    node("ReferenceInformationType", vec![s("Direct")], Vec::new()),
                    node("Normals", vec![Prop::F64s(normals)], Vec::new()),
                ],
            ),
            node(
                "LayerElementMaterial",
                vec![Prop::I32(0)],
                vec![
                    node("Version", vec![Prop::I32(101)], Vec::new()),
                    node("Name", vec![s("")], Vec::new()),
                    node("MappingInformationType", vec![s("AllSame")], Vec::new()),
                    node(
                        "ReferenceInformationType",
                        vec![s("IndexToDirect")],
                        Vec::new(),
                    ),
                    node("Materials", vec![Prop::I32s(vec![0])], Vec::new()),
                ],
            ),
            node(
                "Layer",
                vec![Prop::I32(0)],
                vec![
                    node("Version", vec![Prop::I32(100)], Vec::new()),
                    node(
                        "LayerElement",
                        Vec::new(),
                        vec![
                            node("Type", vec![s("LayerElementNormal")], Vec::new()),
                            node("TypedIndex", vec![Prop::I32(0)], Vec::new()),
                        ],
                    ),
                    node(
                        "LayerElement",
                        Vec::new(),
                        vec![
                            node("Type", vec![s("LayerElementMaterial")], Vec::new()),
                            node("TypedIndex", vec![Prop::I32(0)], Vec::new()),
                        ],
                    ),
                ],
            ),
        ],
    );
    let model = node(
        "Model",
        vec![
            Prop::I64(model_id),
            s(&format!("{name}\x00\x01Model")),
            s("Mesh"),
        ],
        vec![
            node("Version", vec![Prop::I32(232)], Vec::new()),
            // Without it importers that follow the FBX SDK (3ds Max) see no
            // node attribute and bring the model in as a Dummy (#4044).
            node(
                "Properties70",
                Vec::new(),
                vec![p(
                    "DefaultAttributeIndex",
                    "int",
                    "Integer",
                    vec![Prop::I32(0)],
                )],
            ),
            node("Shading", vec![Prop::Bool(true)], Vec::new()),
            node("Culling", vec![s("CullingOff")], Vec::new()),
        ],
    );
    Some((
        [geometry, model],
        [
            link(model_id, parent_id),
            link(geometry_id, model_id),
            link(material_id, model_id),
        ],
    ))
}

const MESH_IDS: i64 = 1_000_000_000;
const LAYER_IDS: i64 = 1_000_000;
const MATERIAL_IDS: i64 = 2_000_000;

fn link(child: i64, parent: i64) -> Node {
    node(
        "C",
        vec![s("OO"), Prop::I64(child), Prop::I64(parent)],
        Vec::new(),
    )
}

/// A Null model grouping the meshes of `layer`.
fn layer_node(id: i64, layer: &str) -> Node {
    node(
        "Model",
        vec![Prop::I64(id), s(&format!("{layer}\x00\x01Model")), s("Null")],
        vec![
            node("Version", vec![Prop::I32(232)], Vec::new()),
            node("Properties70", Vec::new(), Vec::new()),
            node("Shading", vec![Prop::Bool(true)], Vec::new()),
            node("Culling", vec![s("CullingOff")], Vec::new()),
        ],
    )
}

/// A phong material in `color` (0-255 RGB), named `R_G_B`.
fn material_node(id: i64, [r, g, b]: [u8; 3]) -> Node {
    let channel = |c: u8| Prop::F64(f64::from(c) / 255.0);
    node(
        "Material",
        vec![
            Prop::I64(id),
            s(&format!("{r}_{g}_{b}\x00\x01Material")),
            s(""),
        ],
        vec![
            node("Version", vec![Prop::I32(102)], Vec::new()),
            node("ShadingModel", vec![s("phong")], Vec::new()),
            node("MultiLayer", vec![Prop::I32(0)], Vec::new()),
            node(
                "Properties70",
                Vec::new(),
                vec![p(
                    "DiffuseColor",
                    "Color",
                    "",
                    vec![channel(r), channel(g), channel(b)],
                )],
            ),
        ],
    )
}

/// A binary FBX file holding `meshes`; `unit_cm` is the length of one drawing
/// unit in centimetres. `None` when no mesh has a triangle.
pub fn build_fbx(meshes: &[FbxMesh], unit_cm: f64) -> Option<Vec<u8>> {
    let mut objects = Vec::new();
    let mut connections = Vec::new();
    let mut layers: Vec<&str> = Vec::new();
    let mut colors: Vec<[u8; 3]> = Vec::new();
    for (index, item) in meshes.iter().enumerate() {
        let color: [u8; 3] =
            std::array::from_fn(|k| (item.mesh.color[k].clamp(0.0, 1.0) * 255.0).round() as u8);
        let layer = layers.iter().position(|l| *l == item.layer).unwrap_or(layers.len());
        let material = colors.iter().position(|c| *c == color).unwrap_or(colors.len());
        let (layer_id, material_id) = (LAYER_IDS + layer as i64, MATERIAL_IDS + material as i64);
        let Some((nodes, links)) = mesh_nodes(item.mesh, index, &item.name, layer_id, material_id)
        else {
            continue;
        };
        if layer == layers.len() {
            layers.push(&item.layer);
            objects.push(layer_node(layer_id, &item.layer));
            connections.push(link(layer_id, 0));
        }
        if material == colors.len() {
            colors.push(color);
            objects.push(material_node(material_id, color));
        }
        objects.extend(nodes);
        connections.extend(links);
    }
    if objects.is_empty() {
        return None;
    }
    let count = |kind: &str| objects.iter().filter(|o| o.name == kind).count() as i32;
    let object_type = |kind: &'static str, n: i32| {
        node(
            "ObjectType",
            vec![s(kind)],
            vec![node("Count", vec![Prop::I32(n)], Vec::new())],
        )
    };
    let (models, geometries, materials) = (count("Model"), count("Geometry"), count("Material"));
    let axis = |name: &str, value: i32| p(name, "int", "Integer", vec![Prop::I32(value)]);
    let root = [
        node(
            "FBXHeaderExtension",
            Vec::new(),
            vec![
                node("FBXHeaderVersion", vec![Prop::I32(1003)], Vec::new()),
                node("FBXVersion", vec![Prop::I32(VERSION as i32)], Vec::new()),
                node("Creator", vec![s("OpenCADStudio")], Vec::new()),
            ],
        ),
        node("FileId", vec![Prop::Raw(FILE_ID.to_vec())], Vec::new()),
        node("CreationTime", vec![s(CREATION_TIME)], Vec::new()),
        node("Creator", vec![s("OpenCADStudio")], Vec::new()),
        node(
            "GlobalSettings",
            Vec::new(),
            vec![
                node("Version", vec![Prop::I32(1000)], Vec::new()),
                node(
                    "Properties70",
                    Vec::new(),
                    vec![
                        axis("UpAxis", 2),
                        axis("UpAxisSign", 1),
                        axis("FrontAxis", 1),
                        axis("FrontAxisSign", -1),
                        axis("CoordAxis", 0),
                        axis("CoordAxisSign", 1),
                        p(
                            "UnitScaleFactor",
                            "double",
                            "Number",
                            vec![Prop::F64(unit_cm)],
                        ),
                    ],
                ),
            ],
        ),
        node(
            "Definitions",
            Vec::new(),
            vec![
                node("Version", vec![Prop::I32(100)], Vec::new()),
                node(
                    "Count",
                    vec![Prop::I32(1 + models + geometries + materials)],
                    Vec::new(),
                ),
                object_type("GlobalSettings", 1),
                object_type("Model", models),
                object_type("Geometry", geometries),
                object_type("Material", materials),
            ],
        ),
        node("Objects", Vec::new(), objects),
        node("Connections", Vec::new(), connections),
    ];

    let mut out = Vec::new();
    out.extend(HEADER);
    out.extend(VERSION.to_le_bytes());
    for node in &root {
        write_node(&mut out, node);
    }
    out.extend([0u8; 13]);
    out.extend(FOOTER_ID);
    out.extend([0u8; 4]);
    let pad = match (16 - out.len() % 16) % 16 {
        0 => 16,
        pad => pad,
    };
    out.extend(std::iter::repeat_n(0u8, pad));
    out.extend(VERSION.to_le_bytes());
    out.extend([0u8; 120]);
    out.extend(FOOTER_MAGIC);
    Some(out)
}

/// Web: no save dialog — the export continues with a virtual filename and
/// the generated bytes are delivered as a browser download.
#[cfg(target_arch = "wasm32")]
pub async fn pick_fbx_path_owned(stem: String) -> Option<std::path::PathBuf> {
    Some(std::path::PathBuf::from(format!("{stem}.fbx")))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Walk the records the way a reader does and return the top-level
    /// names, checking every end offset lands inside its parent.
    fn top_level_names(bytes: &[u8]) -> Vec<String> {
        fn u32_at(bytes: &[u8], at: usize) -> usize {
            u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize
        }
        fn walk(
            bytes: &[u8],
            mut at: usize,
            end: usize,
            mut names: Option<&mut Vec<String>>,
        ) -> usize {
            loop {
                let record_end = u32_at(bytes, at);
                if record_end == 0 {
                    return at + 13;
                }
                assert!(record_end <= end, "record overruns its parent");
                let name_len = bytes[at + 12] as usize;
                if let Some(names) = names.as_deref_mut() {
                    let name = &bytes[at + 13..at + 13 + name_len];
                    names.push(String::from_utf8(name.to_vec()).unwrap());
                }
                let children = at + 13 + name_len + u32_at(bytes, at + 8);
                if children < record_end {
                    assert_eq!(walk(bytes, children, record_end, None), record_end);
                }
                at = record_end;
            }
        }
        let mut names = Vec::new();
        let end = walk(bytes, 27, bytes.len(), Some(&mut names));
        assert_eq!(&bytes[end..end + 16], &FOOTER_ID);
        assert_eq!(&bytes[bytes.len() - 16..], &FOOTER_MAGIC);
        names
    }

    fn mesh(verts: Vec<[f32; 3]>, indices: Vec<u32>) -> MeshModel {
        MeshModel {
            name: String::new(),
            verts,
            verts_low: Vec::new(),
            normals: Vec::new(),
            indices,
            triangle_material_handles: Vec::new(),
            triangle_colors: Vec::new(),
            color: [1.0; 4],
            selected: false,
        }
    }

    #[test]
    fn a_triangle_writes_a_well_formed_file() {
        let triangle = mesh(
            vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            vec![0, 1, 2],
        );
        let bytes = build_fbx(&[item(&triangle, "0")], 0.1).expect("fbx");
        assert!(bytes.starts_with(HEADER));
        assert_eq!(
            top_level_names(&bytes),
            [
                "FBXHeaderExtension",
                "FileId",
                "CreationTime",
                "Creator",
                "GlobalSettings",
                "Definitions",
                "Objects",
                "Connections",
            ]
        );
        let empty = mesh(Vec::new(), Vec::new());
        assert!(build_fbx(&[item(&empty, "0")], 1.0).is_none());
    }

    fn item<'a>(mesh: &'a MeshModel, layer: &str) -> FbxMesh<'a> {
        FbxMesh {
            mesh,
            name: format!("Mesh_{layer}"),
            layer: layer.to_string(),
        }
    }

    #[test]
    fn meshes_group_under_their_layer_and_share_colour_materials() {
        let triangle = || mesh(vec![[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]], vec![0, 1, 2]);
        let (red, other_red, mut blue) = (triangle(), triangle(), triangle());
        blue.color = [0.0, 0.5, 1.0, 1.0];
        let bytes = build_fbx(
            &[item(&red, "Ballast V"), item(&other_red, "Jordslänt V"), item(&blue, "Ballast V")],
            1.0,
        )
        .expect("fbx");
        let text = String::from_utf8_lossy(&bytes);
        assert_eq!(text.matches("\u{1}Material").count(), 2);
        assert!(text.contains("255_255_255\0\u{1}Material"));
        assert!(text.contains("0_128_255\0\u{1}Material"));
        assert_eq!(text.matches("Null").count(), 2);
        assert!(text.contains("Jordslänt V\0\u{1}Model"));
        assert_eq!(text.matches("DefaultAttributeIndex").count(), 3);
    }
}
