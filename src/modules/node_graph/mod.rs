//! The application's own nodes: selecting drawing objects, reading and
//! writing their properties, creating and editing them, and measuring curves.
//! The `graph` crate hands every call to the application's host (`AppHost::call`),
//! which lands in `AppHost::op`.
//!
//! Edits are replayed: each graph step first undoes what the previous one
//! did (in-place edits restored from their snapshots, created objects
//! erased), so evaluating twice never moves an object twice.

use document::{EntityType, Handle};
use glam::DVec3;
use graph::ops::{b, l, n, s, v};
use graph::value::{list, point};
use graph::{Eval, Spec};
use serde_json::{json, Value};

pub const CATEGORIES: &[&str] = &["Select", "Query", "Create", "Modify", "Model", "Curve"];

pub(crate) const OBJECT: &[&str] = &["object"];
pub(crate) const OBJECTS: &[&str] = &["objects"];
pub(crate) const RESULT: &[&str] = &["result"];
pub(crate) const POINT: &[&str] = &["point"];

pub(crate) const fn host(
    name: &'static str,
    category: &'static str,
    inputs: &'static [graph::ops::Input],
    outputs: &'static [&'static str],
) -> Spec {
    Spec {
        name,
        category,
        inputs,
        outputs,
        eval: Eval::Host,
    }
}

/// A node computed from its inputs alone, in the application's library.
pub(crate) const fn pure(
    name: &'static str,
    category: &'static str,
    inputs: &'static [graph::ops::Input],
    outputs: &'static [&'static str],
    eval: fn(&[Value], &dyn graph::Host) -> Vec<Value>,
) -> Spec {
    Spec {
        name,
        category,
        inputs,
        outputs,
        eval: Eval::Pure(eval),
    }
}

pub const LIBRARY: &[Spec] = &[
    // ── Select ───────────────────────────────────────────────────────────
    host("Selected Objects", "Select", &[], OBJECTS),
    host("All Objects", "Select", &[], OBJECTS),
    host("Objects By Type", "Select", &[s("type", "Line")], OBJECTS),
    host("Objects By Layer", "Select", &[s("layer", "0")], OBJECTS),
    host("Select", "Select", &[l("objects")], OBJECTS),
    // ── Query ────────────────────────────────────────────────────────────
    host("Object Type", "Query", &[v("object")], &["type"]),
    host(
        "Get Property",
        "Query",
        &[v("object"), s("property", "Layer")],
        &["value"],
    ),
    host(
        "Set Property",
        "Query",
        &[v("object"), s("property", "Layer"), v("value")],
        OBJECT,
    ),
    // ── Create ───────────────────────────────────────────────────────────
    host(
        "Polyline By Points",
        "Create",
        &[l("points"), b("closed", false)],
        OBJECT,
    ),
    host("Spline By Points", "Create", &[l("points")], OBJECT),
    host("3D Polyline By Points", "Create", &[l("points")], OBJECT),
    host(
        "Rectangle",
        "Create",
        &[
            v("corner"),
            n("width", 10.0),
            n("height", 5.0),
            n("rotation", 0.0),
        ],
        OBJECT,
    ),
    host(
        "Polygon",
        "Create",
        &[
            v("center"),
            n("radius", 5.0),
            n("sides", 6.0),
            b("circumscribed", false),
            n("rotation", 0.0),
        ],
        OBJECT,
    ),
    host(
        "Donut",
        "Create",
        &[v("center"), n("inside", 0.5), n("outside", 1.0)],
        OBJECT,
    ),
    host(
        "Revision Cloud",
        "Create",
        &[l("points"), n("arc length", 0.5), b("closed", true)],
        OBJECT,
    ),
    host(
        "Aligned Dimension",
        "Create",
        &[v("first"), v("second"), v("location")],
        OBJECT,
    ),
    host(
        "Linear Dimension",
        "Create",
        &[v("first"), v("second"), v("location"), n("angle", 0.0)],
        OBJECT,
    ),
    host(
        "Angular Dimension",
        "Create",
        &[v("vertex"), v("first"), v("second"), v("location")],
        OBJECT,
    ),
    host(
        "Box",
        "Create",
        &[
            v("corner"),
            n("length", 10.0),
            n("width", 10.0),
            n("height", 10.0),
        ],
        OBJECT,
    ),
    host(
        "Wedge",
        "Create",
        &[
            v("corner"),
            n("length", 10.0),
            n("width", 10.0),
            n("height", 10.0),
        ],
        OBJECT,
    ),
    host(
        "Cylinder",
        "Create",
        &[v("center"), n("radius", 5.0), n("height", 10.0)],
        OBJECT,
    ),
    host(
        "Cone",
        "Create",
        &[
            v("center"),
            n("radius", 5.0),
            n("top radius", 0.0),
            n("height", 10.0),
        ],
        OBJECT,
    ),
    host("Sphere", "Create", &[v("center"), n("radius", 5.0)], OBJECT),
    host(
        "Torus",
        "Create",
        &[v("center"), n("radius", 10.0), n("tube radius", 2.0)],
        OBJECT,
    ),
    host(
        "Pyramid",
        "Create",
        &[
            v("center"),
            n("radius", 5.0),
            n("top radius", 0.0),
            n("height", 10.0),
            n("sides", 4.0),
        ],
        OBJECT,
    ),
    host("Region", "Create", &[v("object")], OBJECT),
    host(
        "Extrude",
        "Create",
        &[v("object"), n("height", 10.0)],
        OBJECT,
    ),
    host("Viewport", "Create", &[v("first"), v("second")], OBJECT),
    host(
        "Raster Image",
        "Create",
        &[s("file", ""), v("point"), n("width", 10.0)],
        OBJECT,
    ),
    host(
        "Embedded Image",
        "Create",
        &[s("file", ""), v("point"), n("width", 10.0)],
        OBJECT,
    ),
    host(
        "PDF Underlay",
        "Create",
        &[s("file", ""), s("page", "1"), v("point"), n("scale", 1.0)],
        OBJECT,
    ),
    host(
        "Radius Dimension",
        "Create",
        &[v("object"), v("location")],
        OBJECT,
    ),
    host(
        "Diameter Dimension",
        "Create",
        &[v("object"), v("location")],
        OBJECT,
    ),
    host(
        "Ordinate Dimension",
        "Create",
        &[v("feature"), v("leader")],
        OBJECT,
    ),
    host(
        "Arc Length Dimension",
        "Create",
        &[v("object"), v("location")],
        OBJECT,
    ),
    host(
        "Jogged Radius Dimension",
        "Create",
        &[v("object"), v("center"), v("location"), v("jog")],
        OBJECT,
    ),
    host(
        "Block Reference",
        "Create",
        &[
            s("block", ""),
            v("point"),
            n("scale", 1.0),
            n("rotation", 0.0),
        ],
        OBJECT,
    ),
    // ── Modify ───────────────────────────────────────────────────────────
    host("Move", "Modify", &[v("object"), v("vector")], OBJECT),
    host(
        "Rotate",
        "Modify",
        &[v("object"), v("center"), n("angle", 90.0)],
        OBJECT,
    ),
    host(
        "Scale",
        "Modify",
        &[v("object"), v("center"), n("factor", 2.0)],
        OBJECT,
    ),
    host(
        "Mirror",
        "Modify",
        &[v("object"), v("first"), v("second")],
        OBJECT,
    ),
    host("Copy", "Modify", &[v("object"), v("vector")], OBJECT),
    host(
        "Offset",
        "Modify",
        &[v("object"), n("distance", 1.0), v("side")],
        OBJECTS,
    ),
    host("Trim", "Modify", &[v("object"), v("point")], OBJECTS),
    host("Extend", "Modify", &[v("object"), v("point")], OBJECTS),
    host(
        "Fillet",
        "Modify",
        &[
            v("first"),
            v("first point"),
            v("second"),
            v("second point"),
            n("radius", 1.0),
        ],
        OBJECTS,
    ),
    host(
        "Chamfer",
        "Modify",
        &[
            v("first"),
            v("first point"),
            v("second"),
            v("second point"),
            n("distance", 1.0),
            n("second distance", 1.0),
        ],
        OBJECTS,
    ),
    host(
        "Blend",
        "Modify",
        &[v("first"), v("first point"), v("second"), v("second point")],
        OBJECTS,
    ),
    host(
        "Break",
        "Modify",
        &[v("object"), v("first point"), v("second point")],
        OBJECTS,
    ),
    host(
        "Break At Point",
        "Modify",
        &[v("object"), v("point")],
        OBJECTS,
    ),
    host(
        "Lengthen",
        "Modify",
        &[v("object"), v("point"), n("delta", 1.0)],
        OBJECTS,
    ),
    host("Join", "Modify", &[l("objects")], OBJECTS),
    host("Explode", "Modify", &[l("objects")], OBJECTS),
    host(
        "Convert To Polyline",
        "Modify",
        &[v("object"), v("point")],
        OBJECTS,
    ),
    host("Reverse", "Modify", &[l("objects")], OBJECTS),
    host(
        "Stretch",
        "Modify",
        &[
            v("first corner"),
            v("second corner"),
            v("base"),
            v("second"),
        ],
        OBJECTS,
    ),
    host(
        "Align",
        "Modify",
        &[
            l("objects"),
            v("first source"),
            v("first target"),
            v("second source"),
            v("second target"),
            b("scale", false),
        ],
        OBJECTS,
    ),
    host(
        "Rectangular Array",
        "Modify",
        &[
            l("objects"),
            n("rows", 2.0),
            n("columns", 3.0),
            n("row spacing", 10.0),
            n("column spacing", 10.0),
        ],
        OBJECTS,
    ),
    host(
        "Polar Array",
        "Modify",
        &[
            l("objects"),
            v("center"),
            n("count", 6.0),
            n("angle", 360.0),
        ],
        OBJECTS,
    ),
    host(
        "Path Array",
        "Modify",
        &[l("objects"), v("path"), n("count", 5.0)],
        OBJECTS,
    ),
    host("Boundary", "Modify", &[v("point")], OBJECTS),
    host("Hatch At Point", "Modify", &[v("point")], OBJECTS),
    host("Hatch Objects", "Modify", &[l("objects")], OBJECTS),
    host(
        "Centerline",
        "Modify",
        &[v("first"), v("first point"), v("second"), v("second point")],
        OBJECTS,
    ),
    host("Center Mark", "Modify", &[v("object"), v("point")], OBJECTS),
    // ── Model ────────────────────────────────────────────────────────────
    host("Union", "Model", &[l("objects")], OBJECTS),
    host("Subtract", "Model", &[l("from"), l("objects")], OBJECTS),
    host("Intersection", "Model", &[l("objects")], OBJECTS),
    host(
        "Revolve",
        "Model",
        &[
            l("objects"),
            v("axis start"),
            v("axis end"),
            n("angle", 360.0),
        ],
        OBJECTS,
    ),
    host("Sweep", "Model", &[l("objects"), v("path")], OBJECTS),
    host("Loft", "Model", &[l("sections")], OBJECTS),
    host(
        "Extrude Along Path",
        "Model",
        &[l("objects"), v("path")],
        OBJECTS,
    ),
    host(
        "Extrude Tapered",
        "Model",
        &[l("objects"), n("height", 10.0), n("taper", 5.0)],
        OBJECTS,
    ),
    host(
        "Fillet Edge",
        "Model",
        &[v("solid"), v("edge point"), n("radius", 1.0)],
        OBJECTS,
    ),
    host(
        "Chamfer Edge",
        "Model",
        &[v("solid"), v("edge point"), n("distance", 1.0)],
        OBJECTS,
    ),
    host(
        "Shell",
        "Model",
        &[v("solid"), v("face point"), n("thickness", 1.0)],
        OBJECTS,
    ),
    host(
        "Slice",
        "Model",
        &[l("objects"), v("first"), v("second"), v("third"), v("keep")],
        OBJECTS,
    ),
    host(
        "Thicken",
        "Model",
        &[l("objects"), n("thickness", 1.0)],
        OBJECTS,
    ),
    host(
        "Presspull",
        "Model",
        &[v("object"), v("point"), n("distance", 5.0)],
        OBJECTS,
    ),
    host(
        "3D Rotate",
        "Model",
        &[
            l("objects"),
            v("axis start"),
            v("axis end"),
            n("angle", 90.0),
        ],
        OBJECTS,
    ),
    host(
        "3D Mirror",
        "Model",
        &[l("objects"), v("first"), v("second"), v("third")],
        OBJECTS,
    ),
    // ── Curve ────────────────────────────────────────────────────────────
    host("Curve Length", "Curve", &[v("curve")], RESULT),
    host("Curve Area", "Curve", &[v("curve")], RESULT),
    host("Curve Endpoints", "Curve", &[v("curve")], &["start", "end"]),
    host(
        "Point At Parameter",
        "Curve",
        &[v("curve"), n("t", 0.5)],
        POINT,
    ),
    host(
        "Point At Distance",
        "Curve",
        &[v("curve"), n("distance", 0.0)],
        POINT,
    ),
    host(
        "Parameter At Point",
        "Curve",
        &[v("curve"), v("point")],
        &["t"],
    ),
    host(
        "Divide Curve",
        "Curve",
        &[v("curve"), n("count", 10.0)],
        &["points"],
    ),
    host("Intersect", "Curve", &[v("a"), v("b")], &["points"]),
    // ── Generic data (see `data`), under the graph's own categories ──────
    pure("Expression", "Math",
        &[s("expression", "a + b"), n("a", 0.0), n("b", 0.0), n("c", 0.0), n("d", 0.0), n("x", 0.0), n("y", 0.0)],
        RESULT, data::expression),
    pure("Interpolate Values", "Math", &[l("x list"), l("y list"), n("x", 0.0)], &["y"], data::interpolate_values),
    pure("Choose", "Logic",
        &[n("index", 0.0), l("option 0"), l("option 1"), l("option 2"), l("option 3"), l("option 4")],
        &["value"], data::choose),
    pure("Filter", "List", &[l("list"), s("condition", "x > 0")], &["in", "out", "index"], data::filter),
    pure("Cull Pattern", "List", &[l("list"), l("pattern")], &["list"], data::cull_pattern),
    pure("Repeat List", "List", &[l("list"), n("times", 2.0), n("length", 0.0)], &["list"], data::repeat_list),
    pure("Zip", "List", &[l("a"), l("b"), l("c"), l("d")], &["rows"], data::zip),
    pure("Weave", "List", &[l("a"), l("b")], &["list"], data::weave),
    pure("Cross Reference", "List", &[l("a"), l("b")], &["a", "b"], data::cross_reference),
    pure("Graft", "List", &[l("list")], &["list"], data::graft),
    pure("Flatten Once", "List", &[l("list")], &["list"], data::flatten_once),
    pure("List Depth", "List", &[l("list")], &["depth"], data::list_depth),
    pure("Format Number", "Text",
        &[n("value", 0.0), n("decimals", 2.0), n("digits", 1.0), n("group size", 0.0), s("separator", ","),
            s("decimal mark", ".")],
        RESULT, data::format_number_node),
    pure("Format Text", "Text", &[s("template", "P-{a:00}"), v("a"), v("b"), v("c"), v("d")], RESULT,
        data::format_text_node),
    host("Read CSV", "Text", &[s("path", ""), b("header", true)],
        &["column 1", "column 2", "column 3", "column 4", "column 5", "column 6", "column 7", "column 8",
            "rows", "count"]),
    host("Write CSV", "Text", &[l("rows"), s("path", ""), s("separator", ",")], &["text", "written"]),
];

/// Upper bound on generated point counts, as in the graph's own library.
pub(crate) const MAX_ITEMS: usize = 100_000;

/// The node called `name`: the application's first, then the graph's.
pub fn resolve(name: &str) -> Option<&'static Spec> {
    LIBRARY
        .iter()
        .find(|spec| spec.name == name)
        .or_else(|| graph::spec(name))
}

pub fn handle(value: &Value) -> Option<Handle> {
    Some(Handle::new(value.get("handle")?.as_u64()?))
}

pub fn object(handle: Handle) -> Value {
    json!({ "handle": handle.value() })
}

pub(crate) fn vec3(value: &Value) -> Option<DVec3> {
    point(value).map(DVec3::from_array)
}

/// A closed plan polyline through `vertices` at height `z`.
pub(crate) fn closed_polyline(vertices: &[[f64; 2]], z: f64) -> EntityType {
    let mut polyline = document::entities::LwPolyline::new();
    polyline.is_closed = true;
    polyline.elevation = z;
    polyline.vertices = vertices
        .iter()
        .map(|p| document::entities::LwVertex::new(document::types::Vector2::new(p[0], p[1])))
        .collect();
    EntityType::LwPolyline(polyline)
}

/// A pick of `object` at `at`.
pub(crate) fn pick(object: &Value, at: &Value) -> Option<crate::command::StepInput> {
    Some(crate::command::StepInput::EntityPick(
        handle(object)?,
        vec3(at)?,
    ))
}

/// A pick of `object` anywhere on it.
pub(crate) fn pick_on(object: &Value) -> Option<crate::command::StepInput> {
    Some(crate::command::StepInput::EntityPick(
        handle(object)?,
        DVec3::ZERO,
    ))
}

/// The objects of `value` (one or a list) as a finished selection.
pub(crate) fn selection(value: &Value) -> Option<crate::command::StepInput> {
    let handles: Vec<Handle> = list(value).iter().filter_map(handle).collect();
    (!handles.is_empty()).then_some(crate::command::StepInput::SelectionComplete(handles))
}

/// A typed answer.
pub(crate) fn typed(value: impl std::fmt::Display) -> crate::command::StepInput {
    crate::command::StepInput::Text(value.to_string())
}

/// A history transform placing a primitive at `origin`.
pub(crate) fn placed(origin: DVec3) -> [f64; 16] {
    glam::DMat4::from_translation(origin).to_cols_array()
}

pub(crate) fn same_plane(a: &ocs_geom::space::Plane, b: &ocs_geom::space::Plane) -> bool {
    let close = |p: [f64; 3], q: [f64; 3]| p.iter().zip(q).all(|(x, y)| (x - y).abs() <= 1e-9);
    close(a.origin, b.origin) && close(a.x_axis, b.x_axis) && close(a.y_axis, b.y_axis)
}

pub(crate) mod data;
pub(crate) mod expr;
