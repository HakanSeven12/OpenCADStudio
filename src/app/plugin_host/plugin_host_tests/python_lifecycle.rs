//! Entities made, changed and erased by a Python plugin over IPC.

use super::*;

#[test]
fn staged_python_polygon_mesh_lifecycle_over_real_ipc() {
    run_mesh_lifecycle(&MeshCase {
        create: concat!(
            "verts = [{'location': P(i, j, 0.0)} for i in range(3) for j in range(3)]\n",
            "doc.create_entity('PolygonMesh', m_vertex_count=3, n_vertex_count=3, vertices=verts)\n"
        ),
        edit: concat!(
            "mesh = doc.entities[HANDLE]\n",
            "verts = mesh.vertices\n",
            "verts[4]['location'] = P(1.0, 1.0, 2.5)\n",
            "with doc.transaction('Edit mesh'):\n",
            "    mesh.vertices = verts\n",
            "    mesh.m_smooth_density = 6\n",
            "    mesh.n_smooth_density = 6\n",
            "    mesh.smooth_type = 'Cubic'\n",
            "doc.selection = [mesh]\n"
        ),
        rejects: &[
            ("'m_vertex_count':4", "requires 12"),
            ("'n_vertex_count':1", "at least 2"),
            ("'m_smooth_density':-1", "non-negative"),
            ("'elevation':float('nan')", "finite"),
            ("'normal':{'x':0.0,'y':0.0,'z':0.0}", "nonzero"),
            (
                "'vertices':[{'location':{'x':float('nan'),'y':0.0,'z':0.0}}]*9",
                "finite",
            ),
            ("'smooth_type':'Spline'", "unsupported"),
        ],
        is_kind: |entity| matches!(entity, EntityType::PolygonMesh(_)),
        digest: |entity| match entity {
            EntityType::PolygonMesh(m) => format!(
                "{}x{} v{} z{} d{}/{} {:?}",
                m.m_vertex_count,
                m.n_vertex_count,
                m.vertices.len(),
                m.vertices[4].location.z,
                m.m_smooth_density,
                m.n_smooth_density,
                m.smooth_type
            ),
            _ => "wrong kind".into(),
        },
        reedit: |entity| {
            if let EntityType::PolygonMesh(m) = entity {
                m.vertices[0].location.z = 1.0;
            }
        },
        expect_created: "3x3 v9 z0 d0/0 NoSmooth",
        expect_edited: "3x3 v9 z2.5 d6/6 Cubic",
        expect_reedited: "3x3 v9 z2.5 d6/6 Cubic",
        expect_edited_dwg: "",
        expect_reedited_dwg: "",
        expect_edited_dxf: "",
        expect_reedited_dxf: "",
    });
}

#[test]
fn staged_python_polyface_mesh_lifecycle_over_real_ipc() {
    run_mesh_lifecycle(&MeshCase {
        create: concat!(
            "verts = [{'location': P(0.0, 0.0, 0.0)}, {'location': P(4.0, 0.0, 0.0)},\n",
            "         {'location': P(4.0, 4.0, 0.0)}, {'location': P(0.0, 4.0, 0.0)}]\n",
            "faces = [{'index1': 1, 'index2': 2, 'index3': 3}, {'index1': 1, 'index2': 3, 'index3': 4}]\n",
            "doc.create_entity('PolyfaceMesh', vertices=verts, faces=faces)\n"
        ),
        edit: concat!(
            "mesh = doc.entities[HANDLE]\n",
            "verts = mesh.vertices\n",
            "verts[2]['location'] = P(4.0, 4.0, 3.0)\n",
            "verts.append({'location': P(2.0, 6.0, 0.0)})\n",
            "faces = mesh.faces\n",
            "faces.append({'index1': 3, 'index2': -4, 'index3': 5})\n",
            "with doc.transaction('Edit mesh'):\n",
            "    mesh.vertices = verts\n",
            "    mesh.faces = faces\n",
            "doc.selection = [mesh]\n"
        ),
        rejects: &[
            (
                "'faces':[{'index1':1,'index2':2,'index3':9}]",
                "references vertex 9",
            ),
            (
                "'faces':[{'index1':1,'index2':2}]",
                "at least 3 vertex indices",
            ),
            ("'faces':[]", "at least 1 face"),
            (
                "'vertices':[{'location':{'x':0.0,'y':0.0,'z':0.0}}]",
                "at least 3",
            ),
            ("'thickness':float('inf')", "finite"),
            ("'seqend_handle':5", "read-only"),
        ],
        is_kind: |entity| matches!(entity, EntityType::PolyfaceMesh(_)),
        digest: |entity| match entity {
            EntityType::PolyfaceMesh(m) => format!(
                "v{} f{} z{} last {:?}",
                m.vertices.len(),
                m.faces.len(),
                m.vertices[2].location.z,
                m.faces.last().map(|f| (f.index1, f.index2, f.index3))
            ),
            _ => "wrong kind".into(),
        },
        reedit: |entity| {
            if let EntityType::PolyfaceMesh(m) = entity {
                m.vertices[0].location.z = 1.0;
            }
        },
        expect_created: "v4 f2 z0 last Some((1, 3, 4))",
        expect_edited: "v5 f3 z3 last Some((3, -4, 5))",
        expect_reedited: "v5 f3 z3 last Some((3, -4, 5))",
        expect_edited_dwg: "",
        expect_reedited_dwg: "",
        expect_edited_dxf: "",
        expect_reedited_dxf: "",
    });
}

#[test]
fn staged_python_mesh_lifecycle_over_real_ipc() {
    run_mesh_lifecycle(&MeshCase {
        create: concat!(
            "verts = [P(0.0, 0.0, 0.0), P(4.0, 0.0, 0.0), P(4.0, 4.0, 0.0), P(0.0, 4.0, 0.0)]\n",
            "doc.create_entity('Mesh', vertices=verts, faces=[{'vertices': [0, 1, 2, 3]}],\n",
            "    edges=[{'start': 0, 'end': 1, 'crease': 1.5}])\n"
        ),
        edit: concat!(
            "mesh = doc.entities[HANDLE]\n",
            "verts = mesh.vertices\n",
            "verts.append(P(2.0, 6.0, 0.0))\n",
            "faces = mesh.faces\n",
            "faces.append({'vertices': [3, 2, 4]})\n",
            "with doc.transaction('Edit mesh'):\n",
            "    mesh.vertices = verts\n",
            "    mesh.faces = faces\n",
            "    mesh.subdivision_level = 1\n",
            "doc.selection = [mesh]\n"
        ),
        rejects: &[
            ("'faces':[{'vertices':[0,1,9]}]", "references vertex 9"),
            ("'faces':[{'vertices':[0,1]}]", "at least 3 vertices"),
            ("'edges':[{'start':0,'end':9}]", "out of range"),
            ("'edges':[{'start':2,'end':2}]", "identical endpoints"),
            (
                "'edges':[{'start':0,'end':1,'crease':-1.0}]",
                "non-negative",
            ),
            ("'subdivision_level':-1", "non-negative"),
            ("'version':3", "read-only"),
        ],
        is_kind: |entity| matches!(entity, EntityType::Mesh(_)),
        digest: |entity| match entity {
            EntityType::Mesh(m) => format!(
                "v{} f{} e{} sub{} crease {:?}",
                m.vertices.len(),
                m.faces.len(),
                m.edges.len(),
                m.subdivision_level,
                m.edges.first().and_then(|e| e.crease)
            ),
            _ => "wrong kind".into(),
        },
        reedit: |entity| {
            if let EntityType::Mesh(m) = entity {
                m.vertices[0].z = 1.0;
            }
        },
        expect_created: "v4 f1 e1 sub0 crease Some(1.5)",
        expect_edited: "v5 f2 e1 sub1 crease Some(1.5)",
        expect_reedited: "v5 f2 e1 sub1 crease Some(1.5)",
        expect_edited_dwg: "",
        expect_reedited_dwg: "",
        expect_edited_dxf: "",
        expect_reedited_dxf: "",
    });
}

#[test]
fn staged_python_helix_lifecycle_over_real_ipc() {
    run_mesh_lifecycle(&MeshCase {
        create: concat!(
            "doc.create_entity('Helix', axis_base_point=P(0.0, 0.0, 0.0), axis_vector=P(0.0, 0.0, 1.0),\n",
            "    start_point=P(5.0, 0.0, 0.0), radius=5.0, turns=3.0, turn_height=2.0)\n"
        ),
        edit: concat!(
            "helix = doc.entities[HANDLE]\n",
            "with doc.transaction('Edit helix'):\n",
            "    helix.turns = 5.0\n",
            "    helix.handedness = False\n",
            "doc.selection = [helix]\n"
        ),
        rejects: &[
            ("'radius':0.0", "greater than zero"),
            ("'turns':-1.0", "greater than zero"),
            ("'turn_height':float('nan')", "greater than zero"),
            ("'axis_vector':{'x':0.0,'y':0.0,'z':0.0}", "nonzero"),
            ("'start_point':{'x':0.0,'y':0.0,'z':3.0}", "on the axis"),
            ("'spline':{}", "read-only"),
            ("'major_version':1", "read-only"),
        ],
        is_kind: |entity| matches!(entity, EntityType::Helix(_)),
        digest: |entity| match entity {
            EntityType::Helix(h) => format!(
                "r{} t{} h{} endz{:.1} ccw{} cp{}",
                h.radius,
                h.turns,
                h.turn_height,
                h.spline.control_points.last().map_or(f64::NAN, |p| p.z),
                h.handedness,
                !h.spline.control_points.is_empty()
            ),
            _ => "wrong kind".into(),
        },
        reedit: |entity| {
            if let EntityType::Helix(h) = entity {
                h.turns = 6.0;
            }
        },
        expect_created: "r5 t3 h2 endz6.0 ccwtrue cptrue",
        expect_edited: "r5 t5 h2 endz10.0 ccwfalse cptrue",
        expect_reedited: "r5 t6 h2 endz10.0 ccwfalse cptrue",
        expect_edited_dwg: "",
        expect_reedited_dwg: "",
        expect_edited_dxf: "",
        expect_reedited_dxf: "",
    });
}

#[test]
fn staged_python_raster_image_lifecycle_over_real_ipc() {
    image::RgbaImage::from_pixel(8, 4, image::Rgba([200, 30, 30, 255]))
        .save(std::env::temp_dir().join("ocs_raster_test.png"))
        .unwrap();
    run_mesh_lifecycle(&MeshCase {
        create: concat!(
            "doc.create_entity('RasterImage', file_path='TMPDIR/ocs_raster_test.png',\n",
            "    insertion_point=P(10.0, 20.0, 0.0), u_vector=P(0.5, 0.0, 0.0), v_vector=P(0.0, 0.5, 0.0))\n"
        ),
        edit: concat!(
            "img = doc.entities[HANDLE]\n",
            "cb = img.clip_boundary\n",
            "cb['vertices'] = [{'x': 1.0, 'y': 1.0}, {'x': 7.0, 'y': 3.0}]\n",
            "with doc.transaction('Edit image'):\n",
            "    img.insertion_point = (12.0, 22.0, 0.0)\n",
            "    img.u_vector = (1.0, 0.0, 0.0)\n",
            "    img.brightness = 70\n",
            "    img.contrast = 40\n",
            "    img.fade = 10\n",
            "    img.clip_boundary = cb\n",
            "    img.clipping_enabled = True\n",
            "doc.selection = [img]\n"
        ),
        rejects: &[
            ("'file_path':'other.png'", "fixed at creation"),
            ("'brightness':101", "within 0..=100"),
            ("'u_vector':{'x':0.0,'y':0.0,'z':0.0}", "not parallel"),
            ("'v_vector':{'x':2.0,'y':0.0,'z':0.0}", "not parallel"),
            ("'size':{'x':5.0,'y':5.0}", "read-only"),
            ("'definition_handle':5", "read-only"),
            ("'flags':64", "unknown or out-of-range bits"),
            ("'clip_boundary':{'vertices':[]}", "at least 2"),
        ],
        is_kind: |entity| matches!(entity, EntityType::RasterImage(_)),
        digest: |entity| match entity {
            EntityType::RasterImage(i) => format!(
                "{} {:.1},{:.1} u{:.1} b{} c{} f{} clip{} n{} {}x{} def{}",
                std::path::Path::new(&i.file_path)
                    .file_name()
                    .unwrap()
                    .to_string_lossy(),
                i.insertion_point.x,
                i.insertion_point.y,
                i.u_vector.x,
                i.brightness,
                i.contrast,
                i.fade,
                i.clipping_enabled,
                i.clip_boundary.vertices.len(),
                i.size.x,
                i.size.y,
                i.definition_handle.is_some()
            ),
            _ => "wrong kind".into(),
        },
        reedit: |entity| {
            if let EntityType::RasterImage(i) = entity {
                i.brightness = 80;
            }
        },
        expect_created: "ocs_raster_test.png 10.0,20.0 u0.5 b50 c50 f0 clipfalse n2 8x4 deftrue",
        expect_edited: "ocs_raster_test.png 12.0,22.0 u1.0 b70 c40 f10 cliptrue n2 8x4 deftrue",
        expect_reedited: "ocs_raster_test.png 12.0,22.0 u1.0 b80 c40 f10 cliptrue n2 8x4 deftrue",
        expect_edited_dwg: "",
        expect_reedited_dwg: "",
        expect_edited_dxf: "",
        expect_reedited_dxf: "",
    });
}

#[test]
fn staged_python_wipeout_lifecycle_over_real_ipc() {
    run_mesh_lifecycle(&MeshCase {
        create: concat!(
            "doc.create_entity('Wipeout', insertion_point=P(0.0, 0.0, 0.0),\n",
            "    u_vector=P(10.0, 0.0, 0.0), v_vector=P(0.0, 6.0, 0.0))\n"
        ),
        edit: concat!(
            "w = doc.entities[HANDLE]\n",
            "with doc.transaction('Edit wipeout'):\n",
            "    w.clip_type = 'Polygonal'\n",
            "    w.clip_boundary_vertices = [{'x': -0.5, 'y': -0.5}, {'x': 0.5, 'y': -0.5}, {'x': 0.0, 'y': 0.5}]\n",
            "    w.insertion_point = (2.0, 3.0, 0.0)\n",
            "    w.clip_mode = 'Inside'\n",
            "doc.selection = [w]\n"
        ),
        rejects: &[
            ("'clip_boundary_vertices':[{'x':0.0,'y':0.0}]", "at least 3"),
            ("'clip_type':'Rectangular'", "exactly 2"),
            ("'u_vector':{'x':0.0,'y':0.0,'z':0.0}", "not parallel"),
            ("'brightness':200", "within 0..=100"),
            ("'size':{'x':0.0,'y':1.0}", "greater than zero"),
            (
                "'insertion_point':{'x':float('nan'),'y':0.0,'z':0.0}",
                "finite",
            ),
            ("'definition_handle':5", "read-only"),
            ("'clip_type':'Circle'", "unsupported"),
        ],
        is_kind: |entity| matches!(entity, EntityType::Wipeout(_)),
        digest: |entity| match entity {
            EntityType::Wipeout(w) => format!(
                "{:?} {:?} n{} at{:.1},{:.1} u{:.1} v{:.1}",
                w.clip_type,
                w.clip_mode,
                w.clip_boundary_vertices.len(),
                w.insertion_point.x,
                w.insertion_point.y,
                w.u_vector.x,
                w.v_vector.y
            ),
            _ => "wrong kind".into(),
        },
        reedit: |entity| {
            if let EntityType::Wipeout(w) = entity {
                w.u_vector.x = 12.0;
            }
        },
        expect_created: "Rectangular Outside n2 at0.0,0.0 u10.0 v6.0",
        expect_edited: "Polygonal Inside n3 at2.0,3.0 u10.0 v6.0",
        expect_reedited: "Polygonal Inside n3 at2.0,3.0 u12.0 v6.0",
        expect_edited_dwg: "",
        expect_reedited_dwg: "",
        // DXF writes a polygonal boundary closed (the first vertex
        // again at the end), and reads it back that way.
        expect_edited_dxf: "Polygonal Inside n4 at2.0,3.0 u10.0 v6.0",
        expect_reedited_dxf: "Polygonal Inside n4 at2.0,3.0 u12.0 v6.0",
    });
}

#[test]
fn staged_python_underlay_lifecycle_over_real_ipc() {
    run_mesh_lifecycle(&MeshCase {
        create: concat!(
            "doc.create_entity('Underlay', underlay_type='Pdf', definition_handle=DEFHANDLE,\n",
            "    insertion_point=P(5.0, 5.0, 0.0), x_scale=2.0, y_scale=2.0)\n"
        ),
        edit: concat!(
            "u = doc.entities[HANDLE]\n",
            "with doc.transaction('Edit underlay'):\n",
            "    u.insertion_point = (8.0, 9.0, 0.0)\n",
            "    u.x_scale = 3.0\n",
            "    u.y_scale = 3.0\n",
            "    u.rotation = 0.5\n",
            "    u.contrast = 70\n",
            "    u.fade = 20\n",
            "    u.clip_boundary_vertices = [{'x': 0.0, 'y': 0.0}, {'x': 4.0, 'y': 3.0}]\n",
            "doc.selection = [u]\n"
        ),
        rejects: &[
            ("'definition_handle':999999", "does not exist"),
            ("'underlay_type':'Dwf'", "does not match its definition"),
            ("'x_scale':0.0", "nonzero"),
            ("'rotation':float('nan')", "finite"),
            ("'contrast':101", "within 0..=100"),
            ("'normal':{'x':0.0,'y':0.0,'z':0.0}", "nonzero"),
            ("'clip_boundary_vertices':[{'x':1.0,'y':1.0}]", "at least 2"),
            ("'flags':64", "unknown or out-of-range bits"),
        ],
        is_kind: |entity| matches!(entity, EntityType::Underlay(_)),
        digest: |entity| match entity {
            EntityType::Underlay(u) => format!(
                "{:?} at{:.1},{:.1} s{:.1} r{:.1} c{} f{} clip{}",
                u.underlay_type,
                u.insertion_point.x,
                u.insertion_point.y,
                u.x_scale,
                u.rotation,
                u.contrast,
                u.fade,
                u.clip_boundary_vertices.len()
            ),
            _ => "wrong kind".into(),
        },
        reedit: |entity| {
            if let EntityType::Underlay(u) = entity {
                u.x_scale = 4.0;
            }
        },
        expect_created: "Pdf at5.0,5.0 s2.0 r0.0 c100 f0 clip0",
        expect_edited: "Pdf at8.0,9.0 s3.0 r0.5 c70 f20 clip2",
        expect_reedited: "Pdf at8.0,9.0 s4.0 r0.5 c70 f20 clip2",
        expect_edited_dwg: "",
        expect_reedited_dwg: "",
        expect_edited_dxf: "",
        expect_reedited_dxf: "",
    });
}

#[test]
fn staged_python_viewport_lifecycle_over_real_ipc() {
    run_mesh_lifecycle(&MeshCase {
        create: concat!(
            "doc.create_entity('Viewport', owner_handle=PAPERSPACE, center=P(100.0, 100.0, 0.0),\n",
            "    width=80.0, height=60.0, view_center=P(0.0, 0.0, 0.0), view_height=50.0)\n"
        ),
        edit: concat!(
            "vp = doc.entities[HANDLE]\n",
            "with doc.transaction('Edit viewport'):\n",
            "    vp.center = (120.0, 110.0, 0.0)\n",
            "    vp.width = 90.0\n",
            "    vp.view_height = 75.0\n",
            "    vp.twist_angle = 0.25\n",
            "    vp.frozen_layers = [LAYER0]\n",
            "doc.selection = [vp]\n"
        ),
        rejects: &[
            ("'width':0.0", "greater than zero"),
            ("'view_height':float('nan')", "greater than zero"),
            ("'view_direction':{'x':0.0,'y':0.0,'z':0.0}", "nonzero"),
            ("'frozen_layers':[999999]", "does not exist"),
            ("'circle_sides':2", "at least 3"),
            ("'id':7", "read-only"),
            ("'clip_boundary_handle':5", "read-only"),
        ],
        is_kind: |entity| matches!(entity, EntityType::Viewport(_)),
        digest: |entity| match entity {
            EntityType::Viewport(v) => format!(
                "at{:.1},{:.1} {:.1}x{:.1} vh{:.1} tw{:.2} frozen{}",
                v.center.x,
                v.center.y,
                v.width,
                v.height,
                v.view_height,
                v.twist_angle,
                v.frozen_layers.len()
            ),
            _ => "wrong kind".into(),
        },
        reedit: |entity| {
            if let EntityType::Viewport(v) = entity {
                v.width = 95.0;
            }
        },
        expect_created: "at100.0,100.0 80.0x60.0 vh50.0 tw0.00 frozen0",
        expect_edited: "at120.0,110.0 90.0x60.0 vh75.0 tw0.25 frozen1",
        expect_reedited: "at120.0,110.0 95.0x60.0 vh75.0 tw0.25 frozen1",
        expect_edited_dwg: "",
        expect_reedited_dwg: "",
        expect_edited_dxf: "",
        expect_reedited_dxf: "",
    });
}

#[test]
fn staged_python_view_border_lifecycle_over_real_ipc() {
    run_mesh_lifecycle(&MeshCase {
        create: concat!(
            "doc.create_entity('ViewBorder', min=[0.0, 0.0], max=[40.0, 30.0], center=[20.0, 15.0], scale=1.0,\n",
            "    active_viewport=VIEWPORTHANDLE, scale_handle=SCALEHANDLE)\n"
        ),
        edit: concat!(
            "vb = doc.entities[HANDLE]\n",
            "with doc.transaction('Edit view border'):\n",
            "    vb.max = [60.0, 45.0]\n",
            "    vb.center = [30.0, 22.5]\n",
            "    vb.scale = 2.0\n",
            "    vb.rotation_angle = 0.3\n",
            "doc.selection = [vb]\n"
        ),
        rejects: &[
            ("'max':[-1.0, 5.0]", "below max"),
            ("'scale':0.0", "greater than zero"),
            ("'rotation_angle':float('nan')", "finite"),
            ("'center':[float('inf'), 0.0]", "finite"),
            ("'active_viewport':999999", "does not exist"),
            ("'scale_handle':999999", "does not exist"),
            ("'version':3", "read-only"),
        ],
        is_kind: |entity| matches!(entity, EntityType::ViewBorder(_)),
        digest: |entity| match entity {
            EntityType::ViewBorder(v) => format!(
                "max{:.1},{:.1} c{:.1},{:.1} s{:.1} r{:.1}",
                v.max[0], v.max[1], v.center[0], v.center[1], v.scale, v.rotation_angle
            ),
            _ => "wrong kind".into(),
        },
        reedit: |entity| {
            if let EntityType::ViewBorder(v) = entity {
                v.scale = 3.0;
            }
        },
        expect_created: "max40.0,30.0 c20.0,15.0 s1.0 r0.0",
        expect_edited: "max60.0,45.0 c30.0,22.5 s2.0 r0.3",
        expect_reedited: "max60.0,45.0 c30.0,22.5 s3.0 r0.3",
        expect_edited_dwg: "",
        expect_reedited_dwg: "",
        expect_edited_dxf: "",
        expect_reedited_dxf: "",
    });
}

#[test]
fn staged_python_light_lifecycle_over_real_ipc() {
    run_mesh_lifecycle(&MeshCase {
        create: concat!(
            "doc.create_entity('Light', name='Key', light_type=3, position=P(10.0, 10.0, 10.0),\n",
            "    target=P(0.0, 0.0, 0.0), intensity=1.5, hotspot_angle=0.4, falloff_angle=0.8,\n",
            "    light_color={'kind': 'Rgb', 'value': {'r': 255, 'g': 240, 'b': 200}})\n"
        ),
        edit: concat!(
            "lt = doc.entities[HANDLE]\n",
            "with doc.transaction('Edit light'):\n",
            "    lt.intensity = 3.0\n",
            "    lt.target = (5.0, 5.0, 0.0)\n",
            "    lt.position = (12.0, 8.0, 10.0)\n",
            "    lt.cast_shadows = True\n",
            "doc.selection = [lt]\n"
        ),
        rejects: &[
            ("'light_type':9", "must be 1 (distant)"),
            ("'intensity':-1.0", "non-negative"),
            (
                "'target':{'x':12.0,'y':8.0,'z':10.0}",
                "different from its position",
            ),
            ("'hotspot_angle':2.0", "must not exceed falloff_angle"),
            ("'position':{'x':float('nan'),'y':0.0,'z':0.0}", "finite"),
            ("'name':''", "empty"),
            ("'class_version':2", "read-only"),
            ("'light_color':{'kind':'Index','value':300}", "Color"),
        ],
        is_kind: |entity| matches!(entity, EntityType::Light(_)),
        digest: |entity| match entity {
            EntityType::Light(l) => format!(
                "{} t{} i{:.1} pos{:.0},{:.0},{:.0} tgt{:.0},{:.0} sh{} {:?}",
                l.name,
                l.light_type,
                l.intensity,
                l.position.x,
                l.position.y,
                l.position.z,
                l.target.x,
                l.target.y,
                l.cast_shadows,
                l.light_color
            ),
            _ => "wrong kind".into(),
        },
        reedit: |entity| {
            if let EntityType::Light(l) = entity {
                l.intensity = 4.0;
            }
        },
        expect_created: "Key t3 i1.5 pos10,10,10 tgt0,0 shfalse Rgb { r: 255, g: 240, b: 200 }",
        expect_edited: "Key t3 i3.0 pos12,8,10 tgt5,5 shtrue Rgb { r: 255, g: 240, b: 200 }",
        expect_reedited: "Key t3 i4.0 pos12,8,10 tgt5,5 shtrue Rgb { r: 255, g: 240, b: 200 }",
        expect_edited_dwg: "",
        expect_reedited_dwg: "",
        expect_edited_dxf: "",
        expect_reedited_dxf: "",
    });
}
