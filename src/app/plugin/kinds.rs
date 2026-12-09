//! The host's kind registry and the field catalog of a kind (API v47,
//! stages S03a, S05a and S05b).
//!
//! A **kind** is an id the host assigns to one object type; ops address
//! objects by kind plus ref, never by DXF name. The registry lists the five
//! civil kinds the first version serves, how the host recognizes an object
//! of each (the DXF name of its arch record, or the object name for the
//! point group), and whether the kind is writable in this version — the
//! host creates the COGO point, the point group and the TIN surface
//! (`entity.create@1`, S05a), changes the COGO point and the point group
//! (`entity.update@1`, S05b) and deletes the COGO point
//! (`entity.delete@1`, S05b); the alignment and the profile stay
//! read-only. The catalog's
//! two `writable` flags mean different things, and the catalog's `notes`
//! say so: a field's flag says the field could be changed in the file
//! format; the kind's flag says whether this version serves writes. The
//! `notes` name, per kind, what each write op serves: the create op takes
//! the writable `/civil` fields its creation functions set (the COGO
//! point's name is change-only), the update op takes the writable `/civil`
//! fields its change functions set, and the delete op names whether the
//! kind is removed at all.
//!
//! A plugin reads a kind's catalog with the op `entity.describe@1`
//! ([`ocs_plugin_api::ops::OP_DESCRIBE`]): each request item names one kind,
//! and the host answers with the kind's catalog as the item's summary JSON
//! text. The catalog has two parts:
//!
//! - **`record`** — the generic record fields, built by the record schema's
//!   own field walk (`app::record_api::append_field_descriptions`) over the
//!   registry types that make up the kind's record, in that walk's existing
//!   shape. The record's identity paths are the read-only fields.
//! - **`civil`** — the decoded civil parameters the first version serves,
//!   each with its path under `/civil`, a type, a one-line meaning and a
//!   `writable` flag.
//!   Parameters the design leaves out of the first version (design speeds,
//!   the surface mesh and neighborhood, point-group override rules) are not
//!   listed.
//!
//! The catalog carries a short fingerprint of the whole catalog text; the
//! bridge read `plugin_ops` lists the same fingerprint, so a plugin can
//! cache a catalog and know when it changed. A kind's catalog text stays
//! under the 64 KiB an item summary may carry; if it did not, the host
//! refuses the item with a reason naming that cap instead of truncating.
//!
//! Reads need no plugin identity in this version. The create op (S05a)
//! checks the calling plugin's `entity.write.<kind>@1` capability against
//! its authenticated identity; nothing else here writes.

use ocs_plugin_api::ops::{self, OpItemOutcome, OpItemResult, OpRequest, OpResponse};

/// One decoded civil parameter of a kind's catalog.
#[derive(Clone)]
pub(crate) struct CivilParam {
    /// The parameter's path under `/civil`.
    pub path: &'static str,
    /// The value's type, named the way the type registry names types.
    pub kind: &'static str,
    /// Whether the value is a list of that type.
    pub sequence: bool,
    /// Whether the field could be changed in the file format. The write ops
    /// take only fields marked writable: `entity.create@1` takes those its
    /// creation functions set, `entity.update@1` those its change functions
    /// set (the COGO point's name is change-only). A read-only field (a
    /// derived value, a host-assigned handle) is refused as a write target.
    pub writable: bool,
    /// A one-line meaning.
    pub meaning: &'static str,
}

/// An "element at a point" resolver a kind may serve: the arch record of an
/// object of the kind and a pick's point, answered with the element's
/// zero-based slot — the position in the element collection the bounded
/// reads serve — or none where the kind names no element under the point.
pub type ElementAtPoint = fn(&document::classes::arch::ArchEntityData, [f64; 3]) -> Option<u32>;

/// The resolver a kind carries when it names no element: the kind's record
/// keeps no element collection a pick can point into.
fn no_element_at_point(_: &document::classes::arch::ArchEntityData, _: [f64; 3]) -> Option<u32> {
    None
}

/// One registered kind: an id, how the host recognizes an object of the
/// kind, where its record lives, and what this version serves.
pub(crate) struct CivilKind {
    /// The kind id ops carry.
    pub id: &'static str,
    /// The DXF name (or object name) an arch record carries to be of this
    /// kind.
    pub dxf_name: &'static str,
    /// The record collection the kind's records live in.
    pub collection: &'static str,
    /// The collection's root type, the way the record schema reports it.
    pub root_type: &'static str,
    /// The registry types that make up the kind's record, each walked by the
    /// record schema's field walk at its path prefix: `(prefix, type)`.
    pub record_roots: &'static [(&'static str, &'static str)],
    /// Whether writes of this kind are served in this version. The host
    /// creates the COGO point, the point group and the TIN surface
    /// (`entity.create@1`), changes the COGO point and the point group
    /// (`entity.update@1`) and deletes the COGO point (`entity.delete@1`);
    /// the alignment and the profile stay read-only — their write
    /// functions need geometry arrays or forms the catalog does not list,
    /// and inventing a form for them is a later decision.
    pub writable: bool,
    /// The decoded civil parameters of the first version, under `/civil`.
    pub civil: &'static [CivilParam],
    /// The element of the kind's record a pick point names, the way the
    /// object picks answer it: the resolver reads the kind's own decode and
    /// answers the element's zero-based slot, or none. The kinds that serve
    /// no element keep the default resolver, which answers none.
    pub element_at_point: ElementAtPoint,
}

/// The record of every entity-backed civil kind: the entity's common part
/// and its arch record, at the paths an entity record serializes them.
const ENTITY_RECORD_ROOTS: &[(&str, &str)] = &[
    ("/common", "EntityCommon"),
    ("/data/Arch", "ArchEntityData"),
];

/// The record of the point group: an arch object under the drawing's
/// objects.
const OBJECT_RECORD_ROOTS: &[(&str, &str)] = &[("", "ArchObject")];

/// The five civil kinds of the first version, in catalog order.
pub(crate) static KINDS: &[CivilKind] = &[
    CivilKind {
        id: "alignment",
        dxf_name: "AECC_ALIGNMENT",
        collection: "entities",
        root_type: "EntityType",
        record_roots: ENTITY_RECORD_ROOTS,
        writable: false,
        civil: &[
            CivilParam {
                path: "/civil/start_station",
                kind: "f64",
                sequence: false,
                writable: false,
                meaning: "Stationing of the alignment's start point.",
            },
            CivilParam {
                path: "/civil/station_equations",
                kind: "StationEquation",
                sequence: true,
                writable: false,
                meaning: "Station equations that renumber the alignment along its length.",
            },
            CivilParam {
                path: "/civil/elements",
                kind: "AlignmentElement",
                sequence: true,
                writable: false,
                meaning: "Tangent, arc and spiral elements the alignment is built from.",
            },
            CivilParam {
                path: "/civil/pieces",
                kind: "AlignmentPiece",
                sequence: true,
                writable: false,
                meaning: "Resolved alignment pieces with the geometry each piece spans.",
            },
            CivilParam {
                path: "/civil/pieces_with_curvature",
                kind: "AlignmentPiece",
                sequence: true,
                writable: false,
                meaning: "Resolved alignment pieces with the curvature at each piece.",
            },
            CivilParam {
                path: "/civil/geometry_points",
                kind: "GeometryPoint",
                sequence: true,
                writable: false,
                meaning: "Alignment geometry points: PIs, curve starts and ends, spiral points.",
            },
            CivilParam {
                path: "/civil/newest_profile",
                kind: "Handle",
                sequence: false,
                writable: false,
                meaning: "Handle of the alignment's newest profile, if it has one.",
            },
            CivilParam {
                path: "/civil/offset_parent",
                kind: "Handle",
                sequence: false,
                writable: false,
                meaning: "Handle of the parent alignment of an offset alignment.",
            },
        ],
        element_at_point: alignment_element_at_point,
    },
    CivilKind {
        id: "profile",
        dxf_name: "AECC_PROFILE",
        collection: "entities",
        root_type: "EntityType",
        record_roots: ENTITY_RECORD_ROOTS,
        writable: false,
        // No decoded parameters in the first version.
        civil: &[],
        element_at_point: no_element_at_point,
    },
    CivilKind {
        id: "tin_surface",
        dxf_name: "AECC_TIN_SURFACE",
        collection: "entities",
        root_type: "EntityType",
        record_roots: ENTITY_RECORD_ROOTS,
        writable: true,
        civil: &[
            CivilParam {
                path: "/civil/elevation_min",
                kind: "f64",
                sequence: false,
                writable: false,
                meaning: "Lowest elevation the surface's drawn triangulation reaches.",
            },
            CivilParam {
                path: "/civil/elevation_max",
                kind: "f64",
                sequence: false,
                writable: false,
                meaning: "Highest elevation the surface's drawn triangulation reaches.",
            },
            CivilParam {
                path: "/civil/name",
                kind: "String",
                sequence: false,
                writable: true,
                meaning: "The surface's name in its record.",
            },
            CivilParam {
                path: "/civil/vertices",
                kind: "u64",
                sequence: false,
                writable: false,
                meaning: "Vertices the surface's triangulation stores.",
            },
            CivilParam {
                path: "/civil/triangles",
                kind: "u64",
                sequence: false,
                writable: false,
                meaning: "Triangles the surface's triangulation stores, visible ones included.",
            },
            CivilParam {
                path: "/civil/visible_triangles",
                kind: "u64",
                sequence: false,
                writable: false,
                meaning: "Triangles the surface draws: inside the boundary and not dropped.",
            },
        ],
        element_at_point: surface_triangle_at_point,
    },
    CivilKind {
        id: "cogo_point",
        dxf_name: "AECC_COGO_POINT",
        collection: "entities",
        root_type: "EntityType",
        record_roots: ENTITY_RECORD_ROOTS,
        writable: true,
        civil: &[
            CivilParam {
                path: "/civil/number",
                kind: "u32",
                sequence: false,
                writable: true,
                meaning: "The point's number in the drawing's point database.",
            },
            CivilParam {
                path: "/civil/name",
                kind: "String",
                sequence: false,
                writable: true,
                meaning: "The point's name, when it has one; change-only: the \
                          create op takes none.",
            },
            CivilParam {
                path: "/civil/description",
                kind: "String",
                sequence: false,
                writable: true,
                meaning: "The point's raw description, when it has one.",
            },
            CivilParam {
                path: "/civil/position",
                kind: "Vector3",
                sequence: false,
                writable: true,
                meaning: "Easting, northing and elevation of the point.",
            },
        ],
        element_at_point: no_element_at_point,
    },
    CivilKind {
        id: "point_group",
        dxf_name: "AECC_POINT_PG",
        collection: "objects",
        root_type: "ObjectType",
        record_roots: OBJECT_RECORD_ROOTS,
        writable: true,
        civil: &[
            CivilParam {
                path: "/civil/name",
                kind: "String",
                sequence: false,
                writable: true,
                meaning: "The group's name; the drawing's automatic group is _All Points.",
            },
            CivilParam {
                path: "/civil/description",
                kind: "String",
                sequence: false,
                writable: true,
                meaning: "The group's description.",
            },
            CivilParam {
                path: "/civil/point_numbers",
                kind: "u32",
                sequence: true,
                writable: true,
                meaning: "Numbers of the points the group's members resolve to.",
            },
            CivilParam {
                path: "/civil/point_style",
                kind: "Handle",
                sequence: false,
                writable: false,
                meaning: "Handle of the group's point style.",
            },
            CivilParam {
                path: "/civil/label_style",
                kind: "Handle",
                sequence: false,
                writable: false,
                meaning: "Handle of the group's label style.",
            },
        ],
        element_at_point: no_element_at_point,
    },
];

/// Finds a registered kind by id.
pub(crate) fn find_kind(id: &str) -> Option<&'static CivilKind> {
    KINDS.iter().find(|kind| kind.id == id)
}

/// The host's field catalog as the recipe's registration and its executor
/// read it (API v54, stage S04): what one (kind, path) answers with — the
/// catalog's own flags for the field, and the listed child-row collection a
/// where path walks rows under, the longest one its form carries. The same
/// source `entity.describe@1` and the reads answer from, so a recipe that
/// registers and the run that follows sit on one truth.
pub(crate) fn recipe_field_fact(
    kind_id: &str,
    path: &str,
) -> ocs_plugin_api::recipe::RecipeFieldFact {
    use ocs_plugin_api::recipe::RecipeFieldFact;
    let Some(kind) = find_kind(kind_id) else {
        return RecipeFieldFact::UNLISTED;
    };
    let host_assigned = crate::plugin::writes::is_host_assigned_path(path);
    // The /civil parameters first: a listed field, or a listed collection
    // the path walks rows under (the where path's full form:
    // "/gradient_points/station" under "/gradient_points").
    for param in kind.civil {
        if path == param.path {
            return RecipeFieldFact {
                known: true,
                writable: param.writable,
                sequence: param.sequence,
                host_assigned: host_assigned,
                // A collection's own path is its row source: the rows are
                // matched at the empty pointer.
                row_source: param.sequence.then(|| param.path.to_owned()),
            };
        }
        if param.sequence && path.starts_with(&format!("{}/", param.path)) {
            return RecipeFieldFact {
                // The where's whole path is not a listed field; the rows it
                // walks are.
                known: false,
                writable: param.writable,
                sequence: true,
                host_assigned: false,
                row_source: Some(param.path.to_owned()),
            };
        }
    }
    // The record part: the same walk the describe catalog serves, with the
    // sequence fields as the collections the where walks too.
    let mut walked = Vec::new();
    for (prefix, type_name) in kind.record_roots {
        crate::app::record_api::append_field_descriptions(
            type_name,
            prefix,
            Some(kind.collection),
            0,
            &mut Vec::new(),
            &mut walked,
        );
    }
    let mut row_source: Option<String> = None;
    for field in &walked {
        let Some(field_path) = field["path"].as_str() else {
            continue;
        };
        if field_path.contains('{') {
            continue;
        }
        if field_path == path {
            let writable = field["writable"].as_bool() == Some(true);
            return RecipeFieldFact {
                known: true,
                writable,
                sequence: field["sequence"].as_bool() == Some(true),
                host_assigned,
                row_source: (field["sequence"].as_bool() == Some(true))
                    .then(|| field_path.to_owned()),
            };
        }
        if field["sequence"].as_bool() == Some(true)
            && path.starts_with(&format!("{field_path}/"))
            && row_source
                .as_deref()
                .map_or(true, |listed| field_path.len() > listed.len())
        {
            row_source = Some(field_path.to_owned());
        }
    }
    if let Some(source) = row_source {
        // The where's whole path is not a listed field; the rows it walks
        // are. The collection's own writable flag decides what the step's
        // rows may write.
        let collection = walked
            .iter()
            .find(|field| field["path"].as_str() == Some(source.as_str()));
        let writable = collection
            .and_then(|field| field["writable"].as_bool())
            .unwrap_or(false);
        return RecipeFieldFact {
            known: false,
            writable,
            sequence: true,
            host_assigned: false,
            row_source: Some(source.to_owned()),
        };
    }
    RecipeFieldFact::UNLISTED
}

/// The registered kind ids, for reasons that name what is known.
pub(crate) fn kind_ids() -> Vec<&'static str> {
    KINDS.iter().map(|kind| kind.id).collect()
}

/// Most triangles one surface pick may examine before it gives up and
/// answers without an element (the boundary's scan cap; a bounded neighborhood
/// read over the same kind is capped the same way). A pick over a larger
/// triangulation names the object but not the triangle.
const MAX_TRIANGLES_EXAMINED: usize = 100_000;

/// The alignment element under `pt`: the element whose solved geometry the
/// pick point lies nearest to. The elements are walked in station order —
/// the same walk `app::civil`'s station math uses — and each element's slot
/// is its position in the `/civil/elements` list the reads serve, so a
/// plugin can index the collection it already read.
fn alignment_element_at_point(
    data: &document::classes::arch::ArchEntityData,
    pt: [f64; 3],
) -> Option<u32> {
    use document::classes::civil as c3d;
    let elements = data.alignment_elements()?;
    let pieces = data.alignment_pieces();
    // Walk the chain in station order, giving each element the pieces it
    // solved into (a spiral-curve-spiral solves into three, every other
    // element into one).
    let mut best: Option<(f64, u32)> = None;
    let mut used = 0usize;
    let mut at = elements.iter().find(|e| e.previous == 0);
    while let Some(element) = at {
        let n = if matches!(
            element.kind,
            c3d::AlignmentElementKind::FreeSpiralCurveSpiral { .. }
        ) {
            3
        } else {
            1
        };
        let own = pieces.get(used..used + n)?;
        used += n;
        let slot = elements
            .iter()
            .position(|e| e.id == element.id)
            .filter(|slot| *slot <= u32::MAX as usize)? as u32;
        for (_, points) in own {
            for window in points.windows(2) {
                let d = segment_distance(pt, window[0], window[1]);
                if best.is_none_or(|(bd, _)| d < bd) {
                    best = Some((d, slot));
                }
            }
        }
        at = (element.next != 0)
            .then(|| elements.iter().find(|x| x.id == element.next))
            .flatten();
    }
    best.map(|(_, slot)| slot)
}

/// The surface triangle under `pt`: the first visible triangle of the decoded
/// triangulation whose XY contains the pick point (a TIN does not overlap
/// itself, so the first hit is the one the cursor is on). The scan is capped:
/// a pick over a larger triangulation answers without an element.
fn surface_triangle_at_point(
    data: &document::classes::arch::ArchEntityData,
    pt: [f64; 3],
) -> Option<u32> {
    let surface = data.tin_surface().or_else(|| data.tin_snapshot())?;
    for (index, triangle) in surface
        .triangles
        .iter()
        .take(MAX_TRIANGLES_EXAMINED)
        .enumerate()
    {
        if !triangle.is_visible() {
            continue;
        }
        let mut corners = [[0.0f64; 2]; 3];
        let mut complete = true;
        for (corner, vertex_index) in corners.iter_mut().zip(triangle.vertices) {
            let Some(vertex) = surface.vertices.get(vertex_index as usize) else {
                complete = false;
                break;
            };
            *corner = [vertex.position.x, vertex.position.y];
        }
        if complete && point_in_triangle(pt, corners) {
            return u32::try_from(index).ok();
        }
    }
    None
}

/// Squared distance from `pt` to the segment `a`-`b` in XY (the pick plane).
fn segment_distance(pt: [f64; 3], a: document::types::Vector2, b: document::types::Vector2) -> f64 {
    let (px, py) = (pt[0], pt[1]);
    let (ax, ay) = (a.x, a.y);
    let (bx, by) = (b.x, b.y);
    let (dx, dy) = (bx - ax, by - ay);
    let length_sq = dx * dx + dy * dy;
    let t = if length_sq <= f64::EPSILON {
        0.0
    } else {
        (((px - ax) * dx + (py - ay) * dy) / length_sq).clamp(0.0, 1.0)
    };
    let (cx, cy) = (ax + t * dx, ay + t * dy);
    let (ex, ey) = (px - cx, py - cy);
    ex * ex + ey * ey
}

/// Whether `pt`'s XY lies inside the triangle `corners` (edge-inclusive, so a
/// pick on a shared edge names the triangle found first).
fn point_in_triangle(pt: [f64; 3], corners: [[f64; 2]; 3]) -> bool {
    let (px, py) = (pt[0], pt[1]);
    let mut sign = 0.0f64;
    for index in 0..3 {
        let [ax, ay] = corners[index];
        let [bx, by] = corners[(index + 1) % 3];
        let cross = (bx - ax) * (py - ay) - (by - ay) * (px - ax);
        if cross == 0.0 {
            continue;
        }
        let current = cross.signum();
        if sign == 0.0 {
            sign = current;
        } else if current != sign {
            return false;
        }
    }
    true
}

/// A kind's catalog without its fingerprint — the text the fingerprint
/// hashes, so the fingerprint never hashes itself.
fn catalog_core_json(kind: &CivilKind) -> String {
    serde_json::to_string(&catalog_core(kind)).unwrap_or_else(|_| "{}".to_owned())
}

/// What the write ops serve for `kind`, as the catalog's notes report it:
/// one line per op, naming the fields and the rules this version serves.
fn write_notes(kind: &CivilKind) -> serde_json::Value {
    let (create, update, delete) = match kind.id {
        "cogo_point" => (
            "This kind is created with its number (the drawing's next free one when \
             none is given), its position — carrying the elevation — and its \
             description; the name is change-only.",
            "entity.update@1 changes this kind's number, position, description and \
             name; a number or name another point already has is refused, and the \
             comparison ignores case like the host's own change function.",
            "entity.delete@1 removes this kind; a named point group whose member \
             list carries the point's number refuses the item unless cascade:true \
             removes the point from those groups in the same undo step.",
        ),
        "point_group" => (
            "This kind is created with its name, its description and its member \
             point numbers, which must exist in the drawing.",
            "entity.update@1 changes this kind's name, description and member \
             numbers; the host's setter rewrites the group's query as the \
             explicit member list, the automatic group _All Points is refused, \
             and a name another group already carries (in any case) is refused.",
            "No delete is served for this kind in this version.",
        ),
        "tin_surface" => (
            "This kind is created with its name, which no other surface of the \
             drawing may carry.",
            "No change is served for this kind in this version.",
            "No delete is served for this kind in this version.",
        ),
        _ => (
            "This kind is not created in this version; its creation functions \
             need geometry arrays the catalog does not list.",
            "No change is served for this kind in this version.",
            "No delete is served for this kind in this version.",
        ),
    };
    serde_json::json!({
        "field_writable": "A field's writable flag says the field could be \
                           changed in the file format.",
        "kind_writable": "The kind's writable flag says whether writes of \
                          the kind are served in this version.",
        "create": format!(
            "entity.create@1 takes the /civil fields marked writable that the \
             creation functions set, with the values in the forms entity.get \
             returns, and needs the capability entity.write.<kind>@1 in the \
             caller's declarations. {create}"
        ),
        "update": format!(
            "entity.update@1 takes set writes whose paths are the /civil fields \
             marked writable that the change functions set, with the values in \
             the forms entity.get returns, under the same capability and the \
             same undo rules as the create op. {update}"
        ),
        "delete": format!("entity.delete@1: {delete}"),
    })
}

/// A kind's catalog value: the kind's identity, its generic record fields
/// (the record schema's field walk, in its existing shape) and its decoded
/// civil parameters.
fn catalog_core(kind: &CivilKind) -> serde_json::Value {
    let mut fields = Vec::new();
    for (prefix, type_name) in kind.record_roots {
        crate::app::record_api::append_field_descriptions(
            type_name,
            prefix,
            Some(kind.collection),
            0,
            &mut Vec::new(),
            &mut fields,
        );
    }
    serde_json::json!({
        "kind": kind.id,
        "dxf_name": kind.dxf_name,
        "writable": kind.writable,
        "notes": write_notes(kind),
        "record": {
            "collection": kind.collection,
            "root_type": kind.root_type,
            "identity_paths": crate::app::record_api::identity_paths(kind.collection),
            "fields": fields,
        },
        "civil": kind
            .civil
            .iter()
            .map(|param| {
                serde_json::json!({
                    "path": param.path,
                    "type": param.kind,
                    "sequence": param.sequence,
                    "writable": param.writable,
                    "meaning": param.meaning,
                })
            })
            .collect::<Vec<_>>(),
    })
}

/// A kind's catalog as the summary text of a `describe` item: the catalog
/// core with the catalog fingerprint included.
fn catalog_json(kind: &CivilKind) -> String {
    let mut catalog = match catalog_core(kind) {
        serde_json::Value::Object(map) => map,
        _ => return "{}".to_owned(),
    };
    catalog.insert(
        "catalog_fingerprint".to_owned(),
        serde_json::Value::String(catalog_fingerprint()),
    );
    serde_json::to_string(&serde_json::Value::Object(catalog)).unwrap_or_else(|_| "{}".to_owned())
}

/// FNV-1a over bytes; the short hash the catalog fingerprint is built from.
fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// The fingerprint of the whole kind catalog: FNV-1a over every kind's id
/// and catalog text (without the fingerprint itself) in catalog order. A
/// plugin caches a catalog against it; the bridge read `plugin_ops` lists
/// the same value.
pub(crate) fn catalog_fingerprint() -> String {
    catalog_fingerprint_of(KINDS)
}

/// The fingerprint over one given list of kinds — [`catalog_fingerprint`]
/// over the registry, and the seam a test changes one kind's catalog
/// through.
fn catalog_fingerprint_of(kinds: &[CivilKind]) -> String {
    let mut text = Vec::new();
    for kind in kinds {
        text.extend_from_slice(kind.id.as_bytes());
        text.push(0);
        text.extend_from_slice(catalog_core_json(kind).as_bytes());
        text.push(0);
    }
    format!("fnv1a64-{:016x}", fnv1a64(&text))
}

/// Serves a well-formed `entity.describe@1` request: the registry rules
/// first (caps, undo, apply — the rules the catalog read follows), then one
/// verdict per item. `Err` refuses the request as a whole.
pub(crate) fn describe(request: &OpRequest) -> Result<OpResponse, String> {
    match ops::check_registry_rules(request) {
        Ok(None) => {}
        Ok(Some(refusal)) => return Ok(refusal),
        Err(message) => return Err(message),
    }
    let results = request
        .items
        .iter()
        .map(|item| OpItemResult {
            item_id: item.item_id,
            outcome: describe_item(&item.args_json),
        })
        .collect();
    Ok(OpResponse {
        request_id: request.request_id,
        results,
        undo_step: None,
    })
}

/// The verdict on one `describe` item: the named kind's catalog, or a
/// per-item refusal with field errors — one per unknown argument key (the
/// path names it), one naming `/kind` when the kind is missing or not
/// text — or, if a catalog ever outgrew the 64 KiB an item summary may
/// carry, a refusal naming that cap instead of a truncated answer.
fn describe_item(args_json: &str) -> OpItemOutcome {
    let parsed: Result<serde_json::Value, _> = serde_json::from_str(args_json);
    let Some(map) = parsed
        .as_ref()
        .ok()
        .and_then(|value| value.as_object())
        .cloned()
    else {
        return refused(
            "InvalidRequest",
            "describe takes {\"kind\":\"<kind id>\"} naming one registered kind",
            vec![kind_field_error()],
        );
    };
    let unknown = map
        .keys()
        .filter(|key| key.as_str() != "kind")
        .cloned()
        .collect::<Vec<_>>();
    if !unknown.is_empty() {
        let field_errors = unknown
            .iter()
            .take(ops::MAX_OP_FIELD_ERRORS)
            .map(|key| ocs_plugin_api::ops::OpFieldError {
                path: ops::clip_text(&format!("/{key}")),
                code: "UnknownKey".to_owned(),
                message: ops::clip_text("describe takes only a \"kind\" key"),
            })
            .collect();
        return refused(
            "InvalidRequest",
            "describe takes no argument keys but \"kind\"",
            field_errors,
        );
    }
    let Some(kind_id) = map.get("kind").and_then(serde_json::Value::as_str) else {
        return refused(
            "InvalidRequest",
            "describe takes {\"kind\":\"<kind id>\"} naming one registered kind",
            vec![kind_field_error()],
        );
    };
    let Some(kind) = find_kind(kind_id) else {
        return refused(
            "UnknownKind",
            &format!(
                "the host knows no kind named {kind_id:?}; registered kinds: {}",
                kind_ids().join(", ")
            ),
            Vec::new(),
        );
    };
    applied_catalog(kind_id, catalog_json(kind))
}

/// The field error for an item whose `kind` is missing or not text.
fn kind_field_error() -> ocs_plugin_api::ops::OpFieldError {
    ocs_plugin_api::ops::OpFieldError {
        path: "/kind".to_owned(),
        code: "InvalidKind".to_owned(),
        message: ops::clip_text("kind must be a text name of one registered kind"),
    }
}

/// The verdict for a built catalog text: applied while it fits the byte cap
/// an item summary may carry, refused with a reason naming the cap beyond
/// it. Factored out so the cap rule is testable without a kind that
/// outgrew the cap.
fn applied_catalog(kind_id: &str, text: String) -> OpItemOutcome {
    if text.len() > ops::MAX_OP_JSON_BYTES {
        return refused(
            "CatalogTooLarge",
            &format!(
                "the catalog of kind {kind_id:?} is {} bytes, more than the {} bytes \
                 one kind's catalog may carry",
                text.len(),
                ops::MAX_OP_JSON_BYTES
            ),
            Vec::new(),
        );
    }
    OpItemOutcome::Applied { summary_json: text }
}

/// One rejected item with a reason and field errors (texts are clipped to
/// the frame cap).
fn refused(
    code: &str,
    message: &str,
    field_errors: Vec<ocs_plugin_api::ops::OpFieldError>,
) -> OpItemOutcome {
    OpItemOutcome::Rejected {
        code: ops::clip_text(code),
        message: ops::clip_text(message),
        field_errors,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ocs_plugin_api::ops::{
        OpApply, OpItem, OpUndo, OpUndoMode, MAX_OP_JSON_BYTES, OP_DESCRIBE,
    };
    use serde_json::json;

    fn item(item_id: u32, args_json: &str) -> OpItem {
        OpItem {
            item_id,
            args_json: args_json.to_owned(),
        }
    }

    fn describe_request(items: Vec<OpItem>) -> OpRequest {
        OpRequest {
            request_id: 31,
            op_id: OP_DESCRIBE.to_owned(),
            undo: None,
            apply: OpApply::AllOrNothing,
            items,
        }
    }

    fn summary_of(response: &OpResponse, index: usize) -> String {
        match &response.results[index].outcome {
            OpItemOutcome::Applied { summary_json } => summary_json.clone(),
            other => panic!("expected an applied item, got {other:?}"),
        }
    }

    /// Done gate: every registered kind answers `entity.describe@1` under
    /// the 64 KiB byte cap, with a parsable catalog.
    #[test]
    fn every_registered_kind_answers_under_the_byte_cap() {
        for kind in KINDS {
            let text = catalog_json(kind);
            assert!(
                text.len() <= MAX_OP_JSON_BYTES,
                "the catalog of {} is {} bytes, over the {} byte cap",
                kind.id,
                text.len(),
                MAX_OP_JSON_BYTES
            );
            let catalog: serde_json::Value = serde_json::from_str(&text).expect("catalog JSON");
            assert_eq!(catalog["kind"], kind.id);
            assert_eq!(catalog["dxf_name"], kind.dxf_name);
            // S05a: the host creates the COGO point, the point group and the
            // TIN surface; the alignment and the profile stay read-only
            // (their creation functions need geometry arrays the catalog
            // does not list).
            assert_eq!(
                catalog["writable"],
                matches!(kind.id, "cogo_point" | "point_group" | "tin_surface"),
                "kind {}",
                kind.id
            );
            assert!(
                catalog["record"]["fields"]
                    .as_array()
                    .is_some_and(|f| !f.is_empty()),
                "{} lists generic record fields",
                kind.id
            );
            assert!(catalog["civil"].is_array());
            for entry in catalog["civil"].as_array().unwrap() {
                assert!(
                    entry.get("writable").is_some_and(|w| w.is_boolean()),
                    "every /civil entry carries its writable flag ({})",
                    kind.id
                );
            }
        }
    }

    /// Since S05b: for a writable kind, the `/civil` fields marked writable
    /// are the arguments the write ops take — the fields the creation
    /// functions set for `entity.create@1`, plus the change-only fields
    /// `entity.update@1` serves (the COGO point's name); every other field
    /// of the catalog (a derived value, a host-assigned handle, a style
    /// reference) is read-only. The alignment and profile list no writable
    /// field, and no kind marks an identity or handle field writable.
    #[test]
    fn a_writable_kinds_writable_civil_fields_are_the_write_arguments() {
        let writable_of = |kind_id: &str| {
            let kind = find_kind(kind_id).unwrap_or_else(|| panic!("{kind_id} is registered"));
            kind.civil
                .iter()
                .filter(|param| param.writable)
                .map(|param| param.path)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            writable_of("cogo_point"),
            vec![
                "/civil/number",
                "/civil/name",
                "/civil/description",
                "/civil/position"
            ]
        );
        assert_eq!(
            writable_of("point_group"),
            vec!["/civil/name", "/civil/description", "/civil/point_numbers"]
        );
        assert_eq!(writable_of("tin_surface"), vec!["/civil/name"]);
        assert!(writable_of("alignment").is_empty());
        assert!(writable_of("profile").is_empty());
        for kind in KINDS {
            for param in kind.civil {
                let pointer = param.path.trim_start_matches("/civil");
                if param.kind == "Handle" || pointer.contains("handle") {
                    assert!(
                        !param.writable,
                        "{} marks the host-assigned field {} writable",
                        kind.id, param.path
                    );
                }
            }
        }
    }

    /// The catalog notes name, per kind, what each write op serves: a
    /// create, an update and a delete line that say which fields the ops
    /// take and which kinds are left out.
    #[test]
    fn the_notes_say_what_the_write_ops_serve_per_kind() {
        for kind in KINDS {
            let notes = catalog_core(kind)["notes"].clone();
            for op in ["create", "update", "delete"] {
                let note = notes[op]
                    .as_str()
                    .unwrap_or_else(|| panic!("the {op} note of kind {} is text", kind.id));
                assert!(
                    note.contains(op),
                    "the {op} note of {} names the op",
                    kind.id
                );
            }
            let expected_update = match kind.id {
                "cogo_point" | "point_group" => "changes this kind",
                _ => "No change is served",
            };
            assert!(
                notes["update"].as_str().unwrap().contains(expected_update),
                "the update note of {} says what is served",
                kind.id
            );
            let expected_delete = match kind.id {
                "cogo_point" => "removes this kind",
                _ => "No delete is served",
            };
            assert!(
                notes["delete"].as_str().unwrap().contains(expected_delete),
                "the delete note of {} says what is served",
                kind.id
            );
        }
        // The change-only field is named as such in the catalog.
        let name = find_kind("cogo_point")
            .unwrap()
            .civil
            .iter()
            .find(|param| param.path == "/civil/name")
            .unwrap();
        assert!(name.writable, "the point's name is changeable");
        assert!(name.meaning.contains("change-only"));
    }

    #[test]
    fn describe_answers_known_kinds_and_refuses_an_unknown_one() {
        let response = describe(&describe_request(vec![
            item(1, r#"{"kind":"alignment"}"#),
            item(2, r#"{"kind":"point_group"}"#),
            item(3, r#"{"kind":"steerline"}"#),
        ]))
        .unwrap();
        assert_eq!(response.results.len(), 3);
        assert_eq!(response.undo_step, None);
        let alignment = summary_of(&response, 0);
        assert!(alignment.contains("\"kind\":\"alignment\""));
        assert!(alignment.contains("AECC_ALIGNMENT"));
        assert!(alignment.contains("\"catalog_fingerprint\""));
        let group = summary_of(&response, 1);
        assert!(group.contains("AECC_POINT_PG"));
        assert!(group.contains("\"collection\":\"objects\""));
        assert!(matches!(
            &response.results[2].outcome,
            OpItemOutcome::Rejected { code, .. } if code == "UnknownKind"
        ));
        assert_eq!(response.check_shape(), Ok(()));
    }

    #[test]
    fn describe_refuses_items_that_name_no_kind() {
        for args in ["{}", "not json", r#"{"kind":42}"#] {
            let response = describe(&describe_request(vec![item(1, args)])).unwrap();
            let OpItemOutcome::Rejected {
                code, field_errors, ..
            } = &response.results[0].outcome
            else {
                panic!("expected a refusal for {args}");
            };
            assert_eq!(code, "InvalidRequest");
            assert!(
                field_errors
                    .iter()
                    .any(|error| error.path == "/kind" && error.code == "InvalidKind"),
                "{args} names /kind"
            );
        }
    }

    /// An item whose arguments carry any key other than `kind` is refused,
    /// with a field error whose path names each unknown key.
    #[test]
    fn describe_refuses_unknown_argument_keys_per_item() {
        let response = describe(&describe_request(vec![item(
            1,
            r#"{"kind":"alignment","paths":["/name"],"grant_id":"g"}"#,
        )]))
        .unwrap();
        let OpItemOutcome::Rejected {
            code, field_errors, ..
        } = &response.results[0].outcome
        else {
            panic!("expected a refusal");
        };
        assert_eq!(code, "InvalidRequest");
        let mut paths: Vec<&str> = field_errors
            .iter()
            .map(|error| error.path.as_str())
            .collect();
        paths.sort_unstable();
        assert_eq!(paths, vec!["/grant_id", "/paths"]);
        assert!(field_errors.iter().all(|error| error.code == "UnknownKey"));
        assert_eq!(response.undo_step, None);
        // A well-formed item next to it is still answered.
        let response = describe(&describe_request(vec![
            item(1, r#"{"kind":"alignment","paths":["/name"]}"#),
            item(2, r#"{"kind":"profile"}"#),
        ]))
        .unwrap();
        assert!(matches!(
            &response.results[0].outcome,
            OpItemOutcome::Rejected { code, .. } if code == "InvalidRequest"
        ));
        assert!(matches!(
            &response.results[1].outcome,
            OpItemOutcome::Applied { .. }
        ));
    }

    /// The registry rules ride along: a read refuses undo settings per item.
    #[test]
    fn describe_refuses_undo_settings_per_item() {
        let mut request = describe_request(vec![item(1, r#"{"kind":"cogo_point"}"#)]);
        request.undo = Some(OpUndo {
            label: "describe".to_owned(),
            mode: OpUndoMode::Auto,
        });
        let response = describe(&request).unwrap();
        assert!(matches!(
            &response.results[0].outcome,
            OpItemOutcome::Rejected { code, .. } if code == "UndoNotAllowed"
        ));
        assert_eq!(response.undo_step, None);
    }

    /// The fingerprint is stable across calls and covers the whole catalog
    /// text: it equals a recompute over the parts, and the hash moves when a
    /// byte of catalog text moves.
    #[test]
    fn fingerprint_is_stable_and_covers_the_catalog() {
        assert_eq!(catalog_fingerprint(), catalog_fingerprint());
        let mut text = Vec::new();
        for kind in KINDS {
            text.extend_from_slice(kind.id.as_bytes());
            text.push(0);
            text.extend_from_slice(catalog_core_json(kind).as_bytes());
            text.push(0);
        }
        assert_eq!(
            catalog_fingerprint(),
            format!("fnv1a64-{:016x}", fnv1a64(&text))
        );
        assert_ne!(fnv1a64(b"kind\x00catalog"), fnv1a64(b"kind\x00catalog!"));
    }

    /// The fingerprint moves when one entry of one kind's parameter list
    /// moves, and stays when nothing changed: the test builds its own copy
    /// of the kind list with one changed entry and fingerprints both.
    #[test]
    fn a_changed_parameter_entry_changes_the_fingerprint_of_a_real_catalog() {
        let with_civil = |kind: &CivilKind, civil: &'static [CivilParam]| CivilKind {
            id: kind.id,
            dxf_name: kind.dxf_name,
            collection: kind.collection,
            root_type: kind.root_type,
            record_roots: kind.record_roots,
            writable: kind.writable,
            civil,
            element_at_point: kind.element_at_point,
        };
        // The unchanged build fingerprints as the registry does.
        assert_eq!(catalog_fingerprint_of(KINDS), catalog_fingerprint());
        assert_eq!(catalog_fingerprint(), catalog_fingerprint());
        // One changed entry in the alignment's parameter list.
        let alignment = find_kind("alignment").unwrap();
        let mut changed = alignment.civil.to_vec();
        changed[0].meaning = "A different one-line meaning.";
        let changed = Box::leak(changed.into_boxed_slice());
        let kinds: Vec<CivilKind> = KINDS
            .iter()
            .map(|kind| {
                if kind.id == alignment.id {
                    with_civil(kind, changed)
                } else {
                    with_civil(kind, kind.civil)
                }
            })
            .collect();
        assert_ne!(
            catalog_fingerprint_of(&kinds),
            catalog_fingerprint(),
            "a changed parameter entry changes the fingerprint"
        );
    }

    /// A catalog over the byte cap is refused with a reason naming the cap,
    /// never truncated.
    #[test]
    fn a_catalog_over_the_cap_is_refused_with_the_cap_named() {
        let outcome = applied_catalog("alignment", "x".repeat(MAX_OP_JSON_BYTES + 1));
        match outcome {
            OpItemOutcome::Rejected { code, message, .. } => {
                assert_eq!(code, "CatalogTooLarge");
                assert!(
                    message.contains(&MAX_OP_JSON_BYTES.to_string()),
                    "the reason names the cap: {message}"
                );
            }
            other => panic!("expected CatalogTooLarge, got {other:?}"),
        }
        assert!(matches!(
            applied_catalog("alignment", "x".repeat(MAX_OP_JSON_BYTES)),
            OpItemOutcome::Applied { .. }
        ));
    }

    /// The record part is the record schema's field walk: identity paths are
    /// read-only, other fields carry the walk's writable marking.
    #[test]
    fn record_part_marks_identity_paths_read_only() {
        let alignment = find_kind("alignment").unwrap();
        let catalog = catalog_core(alignment);
        let field = |path: &str| {
            catalog["record"]["fields"]
                .as_array()
                .unwrap()
                .iter()
                .find(|field| field["path"] == path)
                .unwrap_or_else(|| panic!("missing field {path}"))
        };
        assert_eq!(field("/common/handle")["writable"], false);
        assert_eq!(field("/common/owner_handle")["writable"], false);
        assert_eq!(field("/data/Arch/dxf_name")["writable"], true);
        assert_eq!(catalog["record"]["collection"], "entities");
        assert_eq!(catalog["record"]["root_type"], "EntityType");
        let group = catalog_core(find_kind("point_group").unwrap());
        let field = |path: &str| {
            group["record"]["fields"]
                .as_array()
                .unwrap()
                .iter()
                .find(|field| field["path"] == path)
                .unwrap_or_else(|| panic!("missing field {path}"))
        };
        assert_eq!(field("/handle")["writable"], false);
        assert_eq!(field("/owner")["writable"], false);
        assert_eq!(group["record"]["collection"], "objects");
        assert_eq!(group["record"]["root_type"], "ObjectType");
    }

    /// The first version's omissions hold: no design speeds on the
    /// alignment, no mesh on the surface, no override rules on the point
    /// group, and the profile names no decoded parameters.
    #[test]
    fn civil_entries_stay_within_the_first_version() {
        let paths = |kind_id: &str| {
            let catalog = catalog_core(find_kind(kind_id).unwrap());
            catalog["civil"]
                .as_array()
                .unwrap()
                .iter()
                .map(|entry| entry["path"].as_str().unwrap().to_owned())
                .collect::<Vec<_>>()
        };
        for kind_id in [
            "alignment",
            "profile",
            "tin_surface",
            "cogo_point",
            "point_group",
        ] {
            for path in paths(kind_id) {
                assert!(path.starts_with("/civil/"), "{path} sits under /civil");
            }
        }
        assert!(!paths("alignment").iter().any(|path| path.contains("speed")));
        assert!(!paths("tin_surface")
            .iter()
            .any(|path| path.contains("mesh")));
        assert!(!paths("point_group")
            .iter()
            .any(|path| path.contains("override")));
        assert!(paths("profile").is_empty());
    }

    // ------------------------------------------------- recipe registration
    // (API v54, stage S04): the checks the declared-commands parse carries
    // beside the host's field catalog, and the catalog's own answers.

    /// One plugin's declarations, as the recipe's tests carry them.
    fn recipe_declared_commands(commands: serde_json::Value) -> String {
        serde_json::json!({
            "capabilities": [
                "ui.ribbon@1",
                "entity.write.cogo_point@1",
                "entity.write.point_group@1",
                "entity.write.tin_surface@1",
                "entity.write.alignment@1",
            ],
            "commands": commands,
        })
        .to_string()
    }

    /// One recipe command's declaration, as plugins spell one.
    fn recipe_command(
        id: &str,
        steps: serde_json::Value,
        schema: serde_json::Value,
    ) -> serde_json::Value {
        serde_json::json!({
            "id": id,
            "title": "The recipe",
            "kind": "Recipe",
            "input_schema": schema,
            "undo_label": "Recipe",
            "recipe": { "dialect": "recipe@1", "steps": steps },
        })
    }

    /// The argument schema the tests' recipes take their names from.
    fn points_schema() -> serde_json::Value {
        serde_json::json!({
            "type": "object",
            "properties": {
                "point_a": { "type": "string" },
                "group": { "type": "string" },
                "point_a_rev": { "type": "integer" },
                "group_rev": { "type": "integer" },
                "from": { "type": "number" },
                "to": { "type": "number" },
                "grade": { "type": "number" },
                "text": { "type": "string" },
            },
        })
    }

    /// The whole-field set recipe the fine run drives: two Set steps, each
    /// naming its own point and pre-recipe revision.
    fn two_set_steps() -> serde_json::Value {
        serde_json::json!([
            { "op": "Set", "kind": "cogo_point", "ref": "$args.point_a",
              "expected_rev": "$args.point_a_rev", "path": "/civil/description",
              "value": "$args.text" },
            { "op": "Set", "kind": "cogo_point", "ref": "$args.point_a",
              "expected_rev": "$args.point_a_rev", "path": "/civil/description",
              "value": "$args.text" } ])
    }

    /// The load's own parse, beside the host's kind registry and field
    /// catalog - the checks the spawn carries for a recipe command.
    fn recipe_registration(
        declarations: &str,
    ) -> (Vec<ocs_plugin_api::ops::DeclaredCommand>, Vec<String>) {
        let json = serde_json::from_str::<serde_json::Value>(declarations)
            .expect("declarations JSON");
        ocs_plugin_api::ops::parse_declared_commands(
            &json,
            &ocs_plugin_api::ops::DeclaredCommandGate::host(
                ocs_plugin_api::manifest::API_VERSION,
                &crate::plugin::external::plugin_kind_check,
                &recipe_field_fact,
            ),
        )
    }

    /// The field catalog's own answers for one kind and path: the facts the
    /// recipe's own checks read.
    #[test]
    fn the_field_catalog_answers_the_facts_the_recipe_checks_read() {
        // A listed writable field.
        let fact = recipe_field_fact("cogo_point", "/civil/description");
        assert!(fact.known && fact.writable && !fact.sequence);
        // The point group's own member list: a collection, writable.
        let fact = recipe_field_fact("point_group", "/civil/point_numbers");
        assert!(fact.known && fact.sequence && fact.writable);
        // A where field walks rows under the collection it extends.
        let fact = recipe_field_fact("point_group", "/civil/point_numbers/3");
        assert_eq!(fact.row_source.as_deref(), Some("/civil/point_numbers"));
        // A host-assigned path.
        let fact = recipe_field_fact("point_group", "/handle");
        assert!(fact.host_assigned);
        // An unknown path.
        assert!(!recipe_field_fact("cogo_point", "/civil/not_served").known);
    }

    /// P13: a recipe that targets a host-assigned field, an unknown path, or
    /// an over-cap step count is refused at registration; so is a kind the
    /// registry does not serve, a kind whose writes the declarations do not
    /// grant, an out-of-scope address and an undeclared argument.
    #[test]
    fn p13_registration_refuses_out_of_scope_and_unsafe_recipes() {
        let schema = points_schema();
        let one_set = |path: &str, ref_text: &str| {
            json!([
                { "op": "Set", "kind": "cogo_point", "ref": ref_text,
                  "expected_rev": "$args.point_a_rev", "path": path,
                  "value": "revised" } ])
        };
        // An over-cap step count.
        let steps: Vec<serde_json::Value> = (0..257)
            .map(|index| json!({ "op": "Set", "kind": "cogo_point",
                                 "ref": "$args.point_a",
                                 "expected_rev": "$args.point_a_rev",
                                 "path": "/civil/description", "value": index }))
            .collect();
        let command = recipe_command("test.over", serde_json::Value::from(steps), schema.clone());
        let (commands, problems) =
            recipe_registration(&recipe_declared_commands(json!([command])));
        assert!(commands.is_empty(), "{problems:?}");
        assert!(problems[0].contains("256"), "{problems:?}");

        // A host-assigned field as a Set target: the point group's own
        // handle, a field the catalog lists and the host assigns.
        let command = recipe_command(
            "test.handle",
            json!([{ "op": "Set", "kind": "point_group", "ref": "$args.group",
                     "expected_rev": "$args.group_rev", "path": "/handle",
                     "value": 4 }]),
            schema.clone(),
        );
        let (commands, problems) =
            recipe_registration(&recipe_declared_commands(json!([command])));
        assert!(commands.is_empty(), "{problems:?}");
        assert!(problems[0].contains("host assigns"), "{problems:?}");

        // An unknown path.
        let command = recipe_command(
            "test.unknown",
            one_set("/civil/not_served", "$args.point_a"),
            schema.clone(),
        );
        let (commands, problems) =
            recipe_registration(&recipe_declared_commands(json!([command])));
        assert!(commands.is_empty(), "{problems:?}");
        assert!(problems[0].contains("unknown path"), "{problems:?}");

        // A kind the registry does not serve.
        let command = recipe_command(
            "test.unserved",
            json!([{ "op": "Set", "kind": "gradient", "ref": "$args.point_a",
                     "expected_rev": "$args.point_a_rev", "path": "/civil/name",
                     "value": "revised" }]),
            schema.clone(),
        );
        let (commands, problems) =
            recipe_registration(&recipe_declared_commands(json!([command])));
        assert!(commands.is_empty(), "{problems:?}");
        assert!(problems[0].contains("does not serve"), "{problems:?}");

        // A kind whose writes the declarations do not grant.
        let own_writes = serde_json::json!({
            "capabilities": ["ui.ribbon@1", "entity.write.cogo_point@1"],
            "commands": [recipe_command(
                "test.grant",
                json!([{ "op": "Set", "kind": "point_group", "ref": "$args.group",
                         "expected_rev": "$args.group_rev", "path": "/civil/name",
                         "value": "revised" }]),
                schema.clone(),
            )],
        });
        let (commands, problems) = recipe_registration(&own_writes.to_string());
        assert!(commands.is_empty(), "{problems:?}");
        assert!(
            problems[0].contains("entity.write.point_group@1"),
            "{problems:?}"
        );

        // An out-of-scope address: a step addresses its own literal.
        let command = recipe_command(
            "test.literal",
            one_set("/civil/description", "DEADBEEF"),
            schema.clone(),
        );
        let (commands, problems) =
            recipe_registration(&recipe_declared_commands(json!([command])));
        assert!(commands.is_empty(), "{problems:?}");
        assert!(
            problems[0].contains("addresses an object of its own"),
            "{problems:?}"
        );

        // An argument the schema does not declare (an unsafe reference).
        let command = recipe_command(
            "test.arg",
            one_set("/civil/description", "$args.missing_arg"),
            schema.clone(),
        );
        let (commands, problems) =
            recipe_registration(&recipe_declared_commands(json!([command])));
        assert!(commands.is_empty(), "{problems:?}");
        assert!(problems[0].contains("input schema"), "{problems:?}");

        // The recipe in the plan's own spelling - the station range over
        // gradient points - covers kinds and paths this version serves none
        // of, so registration refuses through the catalog's own answer.
        let command = recipe_command(
            "test.grade",
            json!([{ "op": "SetWhere", "kind": "alignment", "ref": "$args.group",
                     "expected_rev": "$args.group_rev",
                     "where": { "path": "/gradient_points/station",
                                "gte": "$args.from", "lte": "$args.to" },
                     "set": { "path": "grade", "value": "$args.grade" },
                     "row_cap": 10000 }]),
            schema.clone(),
        );
        let (commands, problems) =
            recipe_registration(&recipe_declared_commands(json!([command])));
        assert!(commands.is_empty(), "{problems:?}");
        assert!(problems[0].contains("collection"), "{problems:?}");

        // A recipe inside this version's boundary stands at registration.
        let command = recipe_command("test.fine", two_set_steps(), schema);
        let (commands, problems) =
            recipe_registration(&recipe_declared_commands(json!([command])));
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(commands.len(), 1);
        assert_eq!(
            commands[0].kind,
            ocs_plugin_api::ops::DeclaredCommandKind::Recipe
        );
        assert!(commands[0]
            .recipe
            .as_ref()
            .is_some_and(|recipe| recipe.len() == 2));
    }
}
