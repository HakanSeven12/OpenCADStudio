//! Which properties Quick Properties and the tooltip show of an object
//! (`PropertiesRoot`).
//!
//! In memory every kind of object has its own whole list for each of the
//! two. In the file a kind adds to what its group shows, and nothing can be
//! taken away there: a property goes at a group only when every kind in it
//! shows it, else at each kind that does. The user's lists take the place of
//! the shipped ones as a whole.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use super::changes::{kind_of, prop, Change, Kind, Part};
use super::merge::Cui;
use super::{mouse, CuiFile};
use crate::entities::object::Property;
use crate::entities::property_catalog::{self, property_id};

/// The properties shown, by the name the file has for them, each with the
/// condition it is shown on (`closed`; empty: always).
pub type List = BTreeMap<String, String>;

/// The condition of a property shown of a closed object only.
pub const CLOSED: &str = "closed";

/// Stands for every kind of object, on the page and in the edits. It is not
/// a kind of its own: the parts of objects are not in it.
pub const ALL: &str = "*";

/// The kind that answers for one without a list of its own: an object of a
/// plugin or of a later version.
pub const OTHER: &str = "ENTITY";

/// The parts of an object, with the file's name for the group of each.
pub const PARTS: [(&str, &str); 3] = [("FACE", "Face"), ("EDGE", "Edge"), ("VERTEX", "Vertex")];

/// The parts that have a list, each in its group: the file's name, and the
/// kind of object it is a part of with the group's key behind it.
const PART_KINDS: &[(&str, &str, &str)] = &[
    ("Face", "SolidFace", "SOLIDFACE"),
    ("Face", "SurfaceFace", "SURFACEFACE"),
    ("Face", "MeshFace", "MESHFACE"),
    ("Edge", "2dPolylineSegment", "2DPOLYLINEEDGE"),
    ("Edge", "3dPolylineSegment", "3DPOLYLINEEDGE"),
    ("Edge", "SolidEdge", "SOLIDEDGE"),
    ("Edge", "SurfaceEdge", "SURFACEEDGE"),
    ("Edge", "PolylineSegment", "LWPOLYLINEEDGE"),
    ("Edge", "RegionEdge", "REGIONEDGE"),
    ("Edge", "MeshEdge", "MESHEDGE"),
    ("Vertex", "2dPolylineVertex", "2DPOLYLINEVERTEX"),
    ("Vertex", "3dPolylineVertex", "3DPOLYLINEVERTEX"),
    ("Vertex", "SolidVertex", "SOLIDVERTEX"),
    ("Vertex", "SurfaceVertex", "SURFACEVERTEX"),
    ("Vertex", "PolylineVertex", "LWPOLYLINEVERTEX"),
    ("Vertex", "RegionVertex", "REGIONVERTEX"),
    ("Vertex", "MeshVertex", "MESHVERTEX"),
];

/// The kinds that are open or closed, which the page tells apart.
pub const VARIED: [&str; 5] = [
    "2DPOLYLINE",
    "3DPOLYLINE",
    "ELLIPSE",
    "LWPOLYLINE",
    "SPLINE",
];

/// The two places properties show in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Which {
    Quick,
    Rollover,
}

impl Which {
    pub fn other(self) -> Self {
        match self {
            Which::Quick => Which::Rollover,
            Which::Rollover => Which::Quick,
        }
    }
}

/// What is shown of one kind of object.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ObjectProps {
    /// The kind, by the key a double-click has for it too (`CIRCLE`), one
    /// of [`PARTS`], or as the file names one OCS lacks.
    pub kind: String,
    pub rollover: List,
    /// `None`: the kind is left out of Quick Properties.
    pub quick: Option<List>,
    /// The place the file it came from says nothing of, so an empty list
    /// there is not on purpose.
    pub silent: Option<Which>,
}

impl ObjectProps {
    fn new(kind: &str) -> Self {
        Self {
            kind: kind.to_string(),
            ..Self::default()
        }
    }

    pub fn list(&self, which: Which) -> Option<&List> {
        match which {
            Which::Rollover => Some(&self.rollover),
            Which::Quick => self.quick.as_ref(),
        }
    }

    fn set(&mut self, which: Which, id: &str, condition: Option<&str>) {
        let list = match which {
            Which::Rollover => &mut self.rollover,
            Which::Quick => self.quick.get_or_insert_with(List::default),
        };
        match condition {
            Some(condition) => {
                list.insert(id.to_string(), condition.to_string());
            }
            None => {
                list.remove(id);
            }
        }
    }

    /// Whether the row with field `field` shows; `closed`: whether the
    /// object is.
    pub fn shows(&self, which: Which, field: &str, closed: bool) -> bool {
        self.list(which)
            .and_then(|list| list.get(file_id(field).as_ref()))
            .is_some_and(|condition| condition != CLOSED || closed)
    }
}

/// How a property stands at a kind, or at all of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tick {
    Off,
    On,
    /// At some kinds only.
    Some,
}

/// The rows whose name in the file is not that of their field: the field
/// (as [`property_id`] has it) and the file's name.
const FILE_IDS: &[(&str, &str)] = &[
    ("ins", "PositionPoint"),
    ("loc", "PositionPoint"),
    ("position", "PositionPoint"),
    ("li_p", "PositionPoint"),
    ("s3d_p", "PositionPoint"),
    ("bdy_p", "PositionPoint"),
    ("srf_p", "PositionPoint"),
    ("ul_i", "PositionPoint"),
    ("ri_o", "PositionPoint"),
    ("wo_o", "PositionPoint"),
    ("tbl_insert", "PositionPoint"),
    ("tol_i", "PositionPoint"),
    ("ole", "PositionPoint"),
    ("shp_i", "PositionPoint"),
    ("picked_position", "PositionPoint"),
    ("pl2_vertex", "Vertex"),
    ("pl3_vertex", "Vertex"),
    ("f3_vertex", "Vertex"),
    ("align", "AlignmentPoint"),
    ("att_a", "AlignmentPoint"),
    ("start", "StartPoint"),
    ("ray_b", "StartPoint"),
    ("picked_start", "StartPoint"),
    ("end", "EndPoint"),
    ("picked_end", "EndPoint"),
    ("xl_b", "BasePoint"),
    ("xl_s", "SecondPoint"),
    ("ray_d", "DirectionVector"),
    ("xl_d", "DirectionVector"),
    ("shp_n", "Normal"),
    ("sl_normal", "Normal"),
    ("picked_area", "Area"),
    ("picked_length", "Length"),
    ("picked_rise", "Rise"),
    ("picked_slope", "Slope"),
    ("mesh_surface_area", "SurfaceArea"),
    ("mesh_volume", "Volume"),
    ("mesh_centroid", "Centroid"),
    ("attr", "Attributes"),
    ("att_rot", "Rotation"),
    ("ul_rot", "Rotation"),
    ("shp_rot", "Rotation"),
    ("text_rotation", "Rotation"),
    ("att_h", "Height"),
    ("vp_h", "Height"),
    ("vp_w", "Width"),
    ("text_width", "Width"),
    ("att_wf", "WidthFactor"),
    ("shp_xs", "WidthFactor"),
    ("att_ob", "ObliqueAngle"),
    ("shp_ob", "ObliqueAngle"),
    ("att_default", "Value"),
    ("li_color", "LampColor"),
    ("ri_transparent", "ImageTransparency"),
    ("sl_thickness", "SolidThickness"),
    ("sl_elev", "Elevation"),
    ("li_start", "StartLimit"),
    ("li_end", "EndLimit"),
    ("vp_on", "ViewportOn"),
    ("vp_locked", "DisplayLocked"),
    ("vp_anno_scale", "AnnotationScale"),
    ("vscale_std", "StandardScale"),
    ("vscale", "CustomScale"),
    ("vp_visual_style_handle", "VisualStyle"),
    ("ins_uniform", "UniformScale"),
    ("u_scale", "Scale"),
    ("block", "EffectiveName"),
    ("major_r", "MajorRadius"),
    ("minor_r", "MinorRadius"),
    ("major", "MajorAxis"),
    ("minor", "MinorAxis"),
    ("pattern_type_label", "PatternType"),
    ("style_name", "DimStyle"),
    ("dimension_style", "DimStyle"),
    ("tol_dim_style", "DimStyle"),
    ("text_style_handle", "TextStyle"),
    ("tol_text_style", "TextStyle"),
    ("tbl_style_handle", "TableStyle"),
    ("content", "Contents"),
    ("text_string", "Contents"),
    ("pl2_start_w", "GlobalWidth"),
    ("pl2_seg_start_w", "StartWidth"),
    ("pl2_seg_end_w", "EndWidth"),
    ("pl2_ltype_gen", "LinetypeGeneration"),
    ("pl3_ltype_gen", "LinetypeGeneration"),
    ("plinegen", "LinetypeGeneration"),
    ("pl2_fit_smooth", "FitSmooth"),
    ("pl3_smooth", "FitSmooth"),
    ("path_type", "LeaderType"),
    ("line_type_handle", "LeaderLinetype"),
    ("line_color", "LeaderColor"),
    ("line_weight", "LeaderLineweight"),
    ("enable_dogleg", "HorizontalLanding"),
    ("arrow_block", "Arrow"),
    ("arrowhead_handle", "Arrowhead"),
    ("msh_subdiv_edit", "Smoothness"),
    ("msh_f", "NumberOfFaces"),
    ("msh_v", "NumberOfVertices"),
    ("msh_e", "NumberOfEdges"),
    ("tbl_cols", "Columns"),
];

/// What the fields of one kind of object start with; the file has the
/// property without it.
const FIELD_PREFIXES: &[&str] = &[
    "acis_",
    "att_",
    "bdy_",
    "ext_section_",
    "f3_",
    "li_",
    "ml_",
    "msh_",
    "ole_",
    "pl2_",
    "pl3_",
    "rgn_",
    "ri_",
    "s3d_",
    "shp_",
    "sl_",
    "srf_",
    "tbl_",
    "tol_",
    "ul_",
    "vp_",
    "wo_",
];

/// The name the file has for the property of the row with field `field`:
/// `ArcLength` for `arc_length`.
pub fn file_id(field: &str) -> Cow<'_, str> {
    let id = property_id(field);
    if let Some((_, name)) = FILE_IDS.iter().find(|(own, _)| *own == id) {
        return Cow::Borrowed(name);
    }
    let id = FIELD_PREFIXES
        .iter()
        .find_map(|prefix| id.strip_prefix(prefix))
        .unwrap_or(id);
    let mut out = String::with_capacity(id.len());
    for word in id.split(['_', ' ', '-']) {
        let mut chars = word.chars();
        out.extend(chars.next().map(|c| c.to_ascii_uppercase()));
        out.push_str(chars.as_str());
    }
    Cow::Owned(out)
}

/// The names of rows in other programs' palettes for properties that go by
/// another name here: the kind of object, that name, and the file's name.
const OTHER_NAMES: &[(&str, &str, &str)] = &[
    ("BLOCKREF", "Name", "EffectiveName"),
    ("HATCH", "Type", "PatternType"),
    ("HATCH", "Angle", "PatternAngle"),
    ("HATCH", "Scale", "PatternScale"),
    ("MLINE", "Mline style", "Style"),
    ("MLINE", "Mline justification", "Justification"),
    ("MTEXT", "Text height", "Height"),
    ("MULTILEADER", "Multileader style", "MleaderStyle"),
    ("VIEWPORT", "On", "ViewportOn"),
    ("ACAD_TABLE", "Table width", "Width"),
    ("ACAD_TABLE", "Table height", "Height"),
];

/// Names of properties in other programs' files that go by another name here:
/// the kind of object, that name, and the name it is read as.
const READ_AS: &[(&str, &str, &str)] = &[("MTEXT", "TextHeight", "Height")];

/// The name the property `id` a file has at `kind` is kept under.
fn read_as<'a>(kind: &str, id: &'a str) -> &'a str {
    READ_AS
        .iter()
        .find(|(of, other, _)| of.eq_ignore_ascii_case(kind) && *other == id)
        .map_or(id, |(.., name)| name)
}

/// The name the file has for the property another program's palette calls
/// `name` at `kind`: `Center X` and `Center Y` are one.
pub(super) fn id_of_name(kind: &str, name: &str) -> String {
    let name = name.trim();
    if let Some((.., id)) = OTHER_NAMES
        .iter()
        .find(|(of, other, _)| *of == kind && other.eq_ignore_ascii_case(name))
    {
        return (*id).to_string();
    }
    file_id(&name.to_ascii_lowercase().replace(' ', "_")).into_owned()
}

/// How many of the properties `lists` name are none OCS has.
pub(super) fn unknown(lists: &[ObjectProps]) -> usize {
    let catalog = Catalog::new();
    let mut ids: BTreeSet<&String> = BTreeSet::new();
    for props in lists {
        let quick = props.quick.iter().flat_map(List::keys);
        ids.extend(props.rollover.keys().chain(quick));
    }
    let known = |id: &str| catalog.kinds.iter().any(|(kind, _)| catalog.has(kind, id));
    ids.into_iter().filter(|id| !known(id)).count()
}

/// The groups the file puts kinds in, and the name it has for each kind
/// (`""`: in no group but the one of all objects).
const FILE_KINDS: &[(&str, &str, &str)] = &[
    ("", "3dSolid", "3DSOLID"),
    ("", "3dFace", "3DFACE"),
    ("", "Arc", "ARC"),
    ("Array", "RectangularArray", "ARRAY"),
    ("Array", "PathArray", "PATHARRAY"),
    ("Array", "PolarArray", "POLARARRAY"),
    ("Center Entity", "CenterLine", "CENTERLINE"),
    ("Center Entity", "CenterMark", "CENTERMARK"),
    ("Block", "BlockReference", "BLOCKREF"),
    ("Block", "AttributedBlockReference", "ATTBLOCKREF"),
    ("Block", "DynamicBlockReference", "DYNBLOCKREF"),
    ("Block", "AttributedDynamicBlockReference", "ATTDYNBLOCKREF"),
    ("Block", "ReviewNote", "REVIEWNOTE"),
    ("Block", "ExternalReference", "XREF"),
    ("", "Body", "BODY"),
    ("", "Circle", "CIRCLE"),
    (
        "Dimension",
        "2LineAngularDimension",
        "2LINEANGULARDIMENSION",
    ),
    (
        "Dimension",
        "3PointAngularDimension",
        "3POINTANGULARDIMENSION",
    ),
    ("Dimension", "AlignedDimension", "ALIGNEDDIMENSION"),
    ("Dimension", "ArcDimension", "ARCDIMENSION"),
    ("Dimension", "DiametricDimension", "DIAMETRICDIMENSION"),
    ("Dimension", "RadialDimensionLarge", "RADIALDIMENSIONLARGE"),
    ("Dimension", "OrdinateDimension", "ORDINATEDIMENSION"),
    ("Dimension", "RadialDimension", "RADIALDIMENSION"),
    ("Dimension", "RotatedDimension", "ROTATEDDIMENSION"),
    ("Dimension", "Tolerance", "TOLERANCE"),
    ("", "Ellipse", "ELLIPSE"),
    ("", "Hatch", "HATCH"),
    ("", "Helix", "HELIX"),
    ("Image", "RasterImage", "IMAGE"),
    ("Image", "PointCloud", "ACDBPOINTCLOUDEX"),
    ("Image", "Wipeout", "WIPEOUT"),
    ("Leader", "Leader", "LEADER"),
    ("Leader", "MLeader", "MULTILEADER"),
    ("", "Light", "LIGHT"),
    ("Line", "Line", "LINE"),
    ("Line", "MLine", "MLINE"),
    ("Line", "Ray", "RAY"),
    ("Line", "XLine", "XLINE"),
    ("Mesh", "Mesh", "MESH"),
    ("", "OleFrame", "OLE2FRAME"),
    ("", "Point", "POINT"),
    ("Polyline", "2dPolyline", "2DPOLYLINE"),
    ("Polyline", "3dPolyline", "3DPOLYLINE"),
    ("Polyline", "Polyline", "LWPOLYLINE"),
    ("", "Region", "REGION"),
    ("", "Section", "SECTIONOBJECT"),
    ("", "Shape", "SHAPE"),
    ("", "Solid", "SOLID"),
    ("", "Spline", "SPLINE"),
    ("Surface", "Surface", "SURFACE"),
    ("Surface", "CompositeSurface", "COMPOSITE_SURFACE"),
    ("Surface", "ExtrudedSurface", "EXTRUDEDSURFACE"),
    ("Surface", "LoftedSurface", "LOFTEDSURFACE"),
    ("Surface", "NurbSurface", "NURBSURFACE"),
    ("Surface", "PlaneSurface", "PLANESURF"),
    ("Surface", "RevolvedSurface", "REVOLVEDSURFACE"),
    ("Surface", "SweptSurface", "SWEPTSURFACE"),
    ("", "Table", "ACAD_TABLE"),
    ("", "Legend", "KEYNOTE_LEGEND"),
    ("Text", "AttributeDefinition", "ATTDEF"),
    ("Text", "MText", "MTEXT"),
    ("Text", "Text", "TEXT"),
    ("Underlay", "PdfReference", "PDFUNDERLAY"),
    ("Underlay", "DwfReference", "DWFUNDERLAY"),
    ("Underlay", "DgnReference", "DGNUNDERLAY"),
    ("", "Viewport", "VIEWPORT"),
    ("", "ListedViewport", "LISTED_VIEWPORT"),
    ("", "ProxyEntity", OTHER),
];

/// The group of all objects.
pub(super) const ROOT_GROUP: &str = "Entity";

/// Every kind and part with a list: its group, the file's name and its key.
fn listed() -> impl Iterator<Item = &'static (&'static str, &'static str, &'static str)> {
    FILE_KINDS.iter().chain(PART_KINDS)
}

/// The kind the file means by entity name `name`: one of OCS's, else the
/// name.
pub(super) fn kind_from_file(name: &str) -> &str {
    let name = name.trim();
    listed()
        .find(|(_, file, _)| file.eq_ignore_ascii_case(name))
        .map_or(name, |(.., kind)| kind)
}

/// The file's group and name of `kind`.
fn file_kind(kind: &str) -> (&'static str, &str) {
    listed()
        .find(|(.., own)| own.eq_ignore_ascii_case(kind))
        .map_or(("", kind), |(group, file, _)| (group, file))
}

/// The kinds in the file's group `group`; every kind for [`ROOT_GROUP`].
/// `None`: a group OCS does not know.
fn kinds_in(group: &str) -> Option<Vec<&'static str>> {
    if group.eq_ignore_ascii_case(ROOT_GROUP) {
        return Some(kinds().collect());
    }
    let kinds: Vec<&str> = listed()
        .filter(|(of, ..)| !of.is_empty() && of.eq_ignore_ascii_case(group))
        .map(|(.., kind)| *kind)
        .collect();
    (!kinds.is_empty()).then_some(kinds)
}

/// Whether OCS knows the file's group `name`.
pub(super) fn is_group(name: &str) -> bool {
    kinds_in(name).is_some()
}

/// Whether `name`, that of a kind in the file, stands for a group: one that
/// was a kind of its own before it was told apart.
pub(super) fn stands_for_group(name: &str) -> bool {
    !listed().any(|(_, file, _)| file.eq_ignore_ascii_case(name))
        && !name.eq_ignore_ascii_case(ROOT_GROUP)
        && is_group(name)
}

/// The groups in [`ROOT_GROUP`], in the order they are written.
pub fn groups() -> impl Iterator<Item = &'static str> {
    let mut last = "";
    FILE_KINDS.iter().filter_map(move |(group, ..)| {
        let new = !group.is_empty() && *group != last;
        last = group;
        new.then_some(*group)
    })
}

/// Every kind with a list, [`OTHER`] at the end; the parts are not in it.
pub fn kinds() -> impl Iterator<Item = &'static str> {
    FILE_KINDS.iter().map(|(.., kind)| *kind)
}

/// Whether `kind`, or the group picked, is a part of an object.
pub fn is_part(kind: &str) -> bool {
    if let Some(group) = picked_group(kind) {
        return PARTS.iter().any(|(_, name)| *name == group);
    }
    PART_KINDS
        .iter()
        .any(|(.., key)| key.eq_ignore_ascii_case(kind))
}

/// The lists of the parts an object of `kind` has: a face, an edge and a
/// vertex, as far as it has them.
pub fn parts_of(kind: &str) -> impl Iterator<Item = &'static str> {
    let of = match kind.to_ascii_uppercase().as_str() {
        "3DSOLID" | "BODY" => "SOLID".to_string(),
        "PLANESURF" => "SURFACE".to_string(),
        kind if kind.ends_with("SURFACE") => "SURFACE".to_string(),
        kind => kind.to_string(),
    };
    PART_KINDS
        .iter()
        .filter(move |(group, _, key)| {
            key.strip_prefix(of.as_str())
                .is_some_and(|part| part.eq_ignore_ascii_case(group))
        })
        .map(|(.., key)| *key)
}

// What can be picked on the page beside a kind: all kinds, a group, and the
// open or closed ones of a kind.

/// What stands for the group `kind` is in when that is picked.
pub fn group_of(kind: &str) -> Option<String> {
    listed()
        .find(|(group, _, key)| !group.is_empty() && key.eq_ignore_ascii_case(kind))
        .map(|(group, ..)| group_key(group))
}

/// What stands for the file's group `name` when it is picked.
pub fn group_key(name: &str) -> String {
    format!("@{name}")
}

/// The group `picked` stands for.
pub fn picked_group(picked: &str) -> Option<&str> {
    picked.strip_prefix('@')
}

/// What stands for the open or the closed objects of `kind`.
pub fn varied_key(kind: &str, closed: bool) -> String {
    format!("{kind}:{}", if closed { CLOSED } else { "open" })
}

/// The kind `picked` stands for, and whether for its closed or its open
/// ones only.
pub fn variety(picked: &str) -> (&str, Option<bool>) {
    match picked.split_once(':') {
        Some((kind, which)) => (kind, Some(which == CLOSED)),
        None => (picked, None),
    }
}

/// The kinds `picked` stands for when it is all of them or a group.
pub fn members(picked: &str) -> Option<Vec<&'static str>> {
    if picked == ALL {
        return Some(kinds().collect());
    }
    Some(kinds_in(picked_group(picked)?).unwrap_or_default())
}

/// Whether `kind` is one `picked` stands for.
fn is_in(picked: &str, kind: &str) -> bool {
    if picked == ALL {
        return !is_part(kind);
    }
    match members(picked) {
        Some(kinds) => kinds.iter().any(|k| k.eq_ignore_ascii_case(kind)),
        None => variety(picked).0.eq_ignore_ascii_case(kind),
    }
}

/// The shown name of the file's group `name`, in the user's language.
pub fn group_title(name: &str) -> String {
    match name {
        "Array" => crate::tr!("cui", "props-group-array"),
        "Block" => crate::tr!("cui", "props-group-block"),
        "Center Entity" => crate::tr!("cui", "props-group-center"),
        "Dimension" => crate::tr!("cui", "props-group-dimension"),
        "Image" => crate::tr!("cui", "props-group-image"),
        "Leader" => crate::tr!("cui", "props-group-leader"),
        "Line" => crate::tr!("cui", "props-group-line"),
        "Mesh" => crate::tr!("cui", "props-group-mesh"),
        "Polyline" => crate::tr!("cui", "props-group-polyline"),
        "Surface" => crate::tr!("cui", "props-group-surface"),
        "Text" => crate::tr!("cui", "props-group-text"),
        "Underlay" => crate::tr!("cui", "props-group-underlay"),
        "Face" => crate::tr!("cui", "props-face"),
        "Edge" => crate::tr!("cui", "props-edge"),
        "Vertex" => crate::tr!("cui", "props-vertex"),
        _ => name.to_string(),
    }
}

/// The shown name of the open or the closed objects of a kind.
pub fn variety_title(closed: bool) -> String {
    if closed {
        crate::tr!("cui", "props-closed")
    } else {
        crate::tr!("cui", "props-open")
    }
}

/// The shown name of a kind, a part or whatever is picked, in the user's
/// language.
pub fn kind_title(kind: &str) -> String {
    if let Some(group) = picked_group(kind) {
        return group_title(group);
    }
    if let (kind, Some(closed)) = variety(kind) {
        return format!("{} \u{203a} {}", kind_title(kind), variety_title(closed));
    }
    match kind.to_ascii_uppercase().as_str() {
        ALL => crate::tr!("cui", "props-all-objects"),
        OTHER => crate::tr!("cui", "props-other-objects"),
        "FACE" => crate::tr!("cui", "props-face"),
        "EDGE" => crate::tr!("cui", "props-edge"),
        "VERTEX" => crate::tr!("cui", "props-vertex"),
        "2LINEANGULARDIMENSION" => crate::tr!("cui", "props-dim-angular"),
        "3POINTANGULARDIMENSION" => crate::tr!("cui", "props-dim-angular-3-point"),
        "ALIGNEDDIMENSION" => crate::tr!("cui", "props-dim-aligned"),
        "ARCDIMENSION" => crate::tr!("cui", "props-dim-arc"),
        "DIAMETRICDIMENSION" => crate::tr!("cui", "props-dim-diametric"),
        "RADIALDIMENSIONLARGE" => crate::tr!("cui", "props-dim-jogged"),
        "ORDINATEDIMENSION" => crate::tr!("cui", "props-dim-ordinate"),
        "RADIALDIMENSION" => crate::tr!("cui", "props-dim-radial"),
        "ROTATEDDIMENSION" => crate::tr!("cui", "props-dim-rotated"),
        "SOLIDFACE" => crate::tr!("cui", "props-face-solid"),
        "SURFACEFACE" => crate::tr!("cui", "props-face-surface"),
        "MESHFACE" => crate::tr!("cui", "props-face-mesh"),
        "2DPOLYLINEEDGE" => crate::tr!("cui", "props-edge-2d-polyline"),
        "3DPOLYLINEEDGE" => crate::tr!("cui", "props-edge-3d-polyline"),
        "SOLIDEDGE" => crate::tr!("cui", "props-edge-solid"),
        "SURFACEEDGE" => crate::tr!("cui", "props-edge-surface"),
        "LWPOLYLINEEDGE" => crate::tr!("cui", "props-edge-polyline"),
        "REGIONEDGE" => crate::tr!("cui", "props-edge-region"),
        "MESHEDGE" => crate::tr!("cui", "props-edge-mesh"),
        "2DPOLYLINEVERTEX" => crate::tr!("cui", "props-vertex-2d-polyline"),
        "3DPOLYLINEVERTEX" => crate::tr!("cui", "props-vertex-3d-polyline"),
        "SOLIDVERTEX" => crate::tr!("cui", "props-vertex-solid"),
        "SURFACEVERTEX" => crate::tr!("cui", "props-vertex-surface"),
        "LWPOLYLINEVERTEX" => crate::tr!("cui", "props-vertex-polyline"),
        "REGIONVERTEX" => crate::tr!("cui", "props-vertex-region"),
        "MESHVERTEX" => crate::tr!("cui", "props-vertex-mesh"),
        _ => mouse::kind_title(kind),
    }
}

impl CuiFile {
    /// The lists of exactly `kind`.
    pub fn object_props(&self, kind: &str) -> Option<&ObjectProps> {
        self.object_props
            .iter()
            .find(|p| p.kind.eq_ignore_ascii_case(kind))
    }

    /// The lists an object of `kind` goes by: its own, those of the kind
    /// that stands in for it, else those of any other object.
    pub fn object_props_for(&self, kind: &str) -> Option<&ObjectProps> {
        self.object_props(kind)
            .or_else(|| self.object_props(mouse::stand_in(kind)?))
            .or_else(|| self.object_props(OTHER).filter(|_| !is_part(kind)))
    }

    /// How property `id` stands at `kind`: at some, when only the closed ones
    /// show it. At [`ALL`] or a group only the kinds that `has` it count;
    /// those left out of Quick Properties do not.
    pub fn props_tick(
        &self,
        which: Which,
        kind: &str,
        id: &str,
        has: impl Fn(&str) -> bool,
    ) -> Tick {
        if members(kind).is_none() {
            let (kind, closed) = variety(kind);
            let list = self.object_props_for(kind).and_then(|p| p.list(which));
            let condition = list.and_then(|list| list.get(id));
            return match (condition, closed) {
                (None, _) => Tick::Off,
                (Some(condition), Some(false)) if condition == CLOSED => Tick::Off,
                (Some(condition), None) if condition == CLOSED && VARIED.contains(&kind) => {
                    Tick::Some
                }
                _ => Tick::On,
            };
        }
        let (mut on, mut off) = (false, false);
        let within = members(kind).unwrap_or_default();
        let is_in = |of: &str| match kind {
            ALL => !is_part(of),
            _ => within.iter().any(|k| k.eq_ignore_ascii_case(of)),
        };
        for props in self.object_props.iter().filter(|p| is_in(&p.kind)) {
            let Some(list) = props.list(which).filter(|_| has(&props.kind)) else {
                continue;
            };
            if list.contains_key(id) {
                on = true;
            } else {
                off = true;
            }
        }
        match (on, off) {
            (true, false) => Tick::On,
            (true, true) => Tick::Some,
            _ => Tick::Off,
        }
    }
}

// ── The file ───────────────────────────────────────────────────────────────

/// What an element of the file says: a group's or a kind's own properties.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Said {
    pub rollover: Option<List>,
    pub quick: Option<List>,
}

impl Said {
    fn is_empty(&self) -> bool {
        self.rollover.is_none() && self.quick.is_none()
    }
}

/// The place of `kind` among [`kinds`]; the parts and unknown kinds last.
fn place(kind: &str) -> usize {
    kinds()
        .position(|k| k.eq_ignore_ascii_case(kind))
        .unwrap_or(usize::MAX)
}

/// Put `lists` in the order of [`kinds`].
pub(super) fn sort(lists: &mut [ObjectProps]) {
    lists.sort_by_key(|p| place(&p.kind));
}

/// Add what the file's group `group` says to each kind in it.
pub(super) fn say_group(lists: &mut Vec<ObjectProps>, group: &str, said: &Said) {
    for kind in kinds_in(group).unwrap_or_default() {
        say(lists, kind, said);
    }
    // The kinds OCS has no name for are in the group of all.
    if group.eq_ignore_ascii_case(ROOT_GROUP) {
        let own: Vec<String> = lists
            .iter()
            .map(|p| p.kind.clone())
            .filter(|kind| !is_part(kind) && !kinds().any(|k| k.eq_ignore_ascii_case(kind)))
            .collect();
        for kind in own {
            say(lists, &kind, said);
        }
    }
}

/// Add what the file says of `kind` to its lists. What is there already
/// stays: a kind is read before the group it is in.
pub(super) fn say(lists: &mut Vec<ObjectProps>, kind: &str, said: &Said) {
    if said.is_empty() {
        return;
    }
    let at = match lists.iter().position(|p| p.kind.eq_ignore_ascii_case(kind)) {
        Some(at) => at,
        None => {
            lists.push(ObjectProps::new(kind));
            lists.len() - 1
        }
    };
    let props = &mut lists[at];
    let add = |have: &mut List, said: &List| {
        for (id, condition) in said {
            have.entry(read_as(kind, id).to_string())
                .or_insert_with(|| condition.clone());
        }
    };
    if let Some(rollover) = &said.rollover {
        add(&mut props.rollover, rollover);
    }
    if let Some(quick) = &said.quick {
        add(props.quick.get_or_insert_with(List::default), quick);
    }
}

/// What is written at one element: a group, the groups and kinds in it.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Written {
    pub name: String,
    pub said: Said,
    pub groups: Vec<Written>,
    pub kinds: Vec<(String, Said)>,
}

/// `lists` as the file has them: the group of all objects (`None` when no
/// kind has a list), then those of the parts.
pub(super) fn as_written(lists: &[ObjectProps]) -> (Option<Written>, Vec<Written>) {
    // An empty list is written too: a kind the file is silent about goes by
    // the files below.
    let said = |p: &ObjectProps| Said {
        rollover: Some(p.rollover.clone()),
        quick: p.quick.clone(),
    };
    let (parts, mut objects): (Vec<_>, Vec<_>) = lists.iter().partition(|p| is_part(&p.kind));
    objects.sort_by_key(|p| place(&p.kind));
    let parts = PARTS
        .iter()
        .filter_map(|(_, name)| {
            let kinds = kinds_in(name)?;
            let here = |p: &&&ObjectProps| kinds.iter().any(|k| k.eq_ignore_ascii_case(&p.kind));
            let mut of: Vec<(String, Said)> = parts
                .iter()
                .filter(here)
                .map(|p| (p.kind.clone(), said(p)))
                .collect();
            if of.is_empty() {
                return None;
            }
            Some(Written {
                name: name.to_string(),
                said: shared(&mut of, kinds),
                groups: Vec::new(),
                kinds: named(of),
            })
        })
        .collect();
    if objects.is_empty() {
        return (None, parts);
    }
    let mut left: Vec<(String, Said)> = objects.iter().map(|p| (p.kind.clone(), said(p))).collect();
    let mut root = Written {
        name: ROOT_GROUP.to_string(),
        said: shared(&mut left, kinds().collect()),
        ..Written::default()
    };
    for name in groups() {
        let kinds = kinds_in(name).unwrap_or_default();
        let (mut of, rest): (Vec<_>, Vec<_>) = left
            .into_iter()
            .partition(|(kind, _)| kinds.iter().any(|k| k.eq_ignore_ascii_case(kind)));
        left = rest;
        if of.is_empty() {
            continue;
        }
        let said = shared(&mut of, kinds);
        root.groups.push(Written {
            name: name.to_string(),
            said,
            groups: Vec::new(),
            kinds: named(of),
        });
    }
    root.kinds = named(left);
    (Some(root), parts)
}

/// The kinds of `list` that say something, by their names in the file.
fn named(list: Vec<(String, Said)>) -> Vec<(String, Said)> {
    list.into_iter()
        .filter(|(_, said)| !said.is_empty())
        .map(|(kind, said)| (file_kind(&kind).1.to_string(), said))
        .collect()
}

/// Take what every kind of `list` says out of it, to be said once for all.
/// Only when each of `kinds` is there: the others would get it too.
fn shared(list: &mut [(String, Said)], kinds: Vec<&str>) -> Said {
    let there = |kind: &str| list.iter().any(|(k, _)| k.eq_ignore_ascii_case(kind));
    if !kinds.iter().all(|kind| there(kind)) {
        return Said::default();
    }
    Said {
        rollover: shared_of(list, |said| &mut said.rollover),
        quick: shared_of(list, |said| &mut said.quick),
    }
}

/// [`shared`] for one of the two. An empty list says something too: the
/// kinds are in Quick Properties.
fn shared_of(
    list: &mut [(String, Said)],
    of: impl Fn(&mut Said) -> &mut Option<List>,
) -> Option<List> {
    let mut common: Option<List> = None;
    for (_, said) in list.iter_mut() {
        let own = of(said).as_ref()?;
        match &mut common {
            Some(common) => common.retain(|id, condition| own.get(id) == Some(&*condition)),
            None => common = Some(own.clone()),
        }
    }
    let common = common?;
    for (_, said) in list.iter_mut() {
        let slot = of(said);
        if let Some(own) = slot {
            own.retain(|id, _| !common.contains_key(id));
            if own.is_empty() {
                *slot = None;
            }
        }
    }
    Some(common)
}

// ── Layers and edits ───────────────────────────────────────────────────────

/// `partial`'s lists for the kinds `out` has none for.
pub(super) fn fill(out: &mut CuiFile, partial: &[ObjectProps]) {
    for props in partial {
        if out.object_props(&props.kind).is_none() {
            out.object_props.push(props.clone());
        }
    }
}

/// The user's lists in place of those in `out`; a kind they do not name
/// keeps its own.
pub(super) fn lay_over(out: &mut CuiFile, user: Vec<ObjectProps>) {
    for mut props in user {
        // The place its file says nothing of stays as it is.
        if let (Some(silent), Some(now)) = (props.silent, out.object_props(&props.kind)) {
            match silent {
                Which::Quick => props.quick.clone_from(&now.quick),
                Which::Rollover => props.rollover.clone_from(&now.rollover),
            }
        }
        put(&mut out.object_props, props);
    }
}

/// Put `props` in `list` in place of the one for its kind.
fn put(list: &mut Vec<ObjectProps>, props: ObjectProps) {
    match list
        .iter_mut()
        .find(|p| p.kind.eq_ignore_ascii_case(&props.kind))
    {
        Some(have) => *have = props,
        None => list.push(props),
    }
}

/// Change the lists as in effect (`resolved`) and keep the result in the
/// user's file: all of them, or none when they are those of `below` again.
fn edit(
    user: &mut CuiFile,
    resolved: &CuiFile,
    below: &CuiFile,
    kind: &str,
    mut change: impl FnMut(&mut ObjectProps),
) {
    let mut lists = resolved.object_props.clone();
    if kind == ALL {
        for props in lists.iter_mut().filter(|p| !is_part(&p.kind)) {
            change(props);
        }
    } else {
        for kind in members(kind).unwrap_or_else(|| vec![variety(kind).0]) {
            let mut props = resolved.object_props_for(kind).cloned().unwrap_or_default();
            props.kind = kind.to_string();
            change(&mut props);
            put(&mut lists, props);
        }
    }
    keep(user, below, lists);
}

/// Make `lists` the user's; none when they are those of `below`.
fn keep(user: &mut CuiFile, below: &CuiFile, lists: Vec<ObjectProps>) {
    let same = |p: &ObjectProps| below.object_props(&p.kind) == Some(p);
    user.object_props = if lists.iter().all(same) {
        Vec::new()
    } else {
        lists
    };
}

/// Show property `id` at `kind` ([`ALL`]: at every kind) or not. A kind left
/// out of Quick Properties stays so when all are changed, or its group and
/// another in it is there.
///
/// The file has a condition for the closed objects and none for the open
/// ones: what the open ones show the closed ones do too.
pub fn set(
    user: &mut CuiFile,
    resolved: &CuiFile,
    below: &CuiFile,
    which: Which,
    kind: &str,
    id: &str,
    on: bool,
) {
    let several = members(kind);
    let any_listed = several.iter().flatten().any(|kind| {
        resolved
            .object_props_for(kind)
            .is_some_and(|p| p.list(which).is_some())
    });
    let closed = variety(kind).1;
    edit(user, resolved, below, kind, |props| {
        if props.list(which).is_none() && (!on || kind == ALL || any_listed) {
            return;
        }
        let there = props.list(which).is_some_and(|l| l.contains_key(id));
        match closed {
            Some(false) => return props.set(which, id, Some(if on { "" } else { CLOSED })),
            Some(true) if on && !there => return props.set(which, id, Some(CLOSED)),
            // Shown of the closed ones only: now of all.
            None if on && there && several.is_none() => return props.set(which, id, Some("")),
            _ => {}
        }
        // As shipped again, with its condition.
        let shipped = below
            .object_props(&props.kind)
            .and_then(|p| p.list(which)?.get(id));
        let condition = shipped.map_or("", String::as_str);
        // One already there keeps its own.
        if !on || !there {
            props.set(which, id, on.then_some(condition));
        }
    });
}

/// Show at `kind` ([`ALL`]: at every kind) in the other place what `from`
/// shows.
pub fn copy(user: &mut CuiFile, resolved: &CuiFile, below: &CuiFile, from: Which, kind: &str) {
    edit(user, resolved, below, kind, |props| {
        let Some(list) = props.list(from).cloned() else {
            return;
        };
        match from {
            Which::Quick => props.rollover = list,
            Which::Rollover => props.quick = Some(list),
        }
    });
}

/// Leave `kind` out of Quick Properties, or list it again with what the
/// shipped file or the group of others shows.
pub fn leave_out(user: &mut CuiFile, resolved: &CuiFile, below: &CuiFile, kind: &str, out: bool) {
    edit(user, resolved, below, kind, |props| {
        if out {
            props.quick = None;
        } else if props.quick.is_none() {
            let shipped = below
                .object_props(&props.kind)
                .and_then(|p| p.quick.clone());
            props.quick = Some(shipped.unwrap_or_default());
        }
    });
}

/// Put the shipped lists back at `kind` ([`ALL`]: at every kind). A kind
/// without a shipped list goes by that of the others again.
pub fn revert(user: &mut CuiFile, resolved: &CuiFile, below: &CuiFile, kind: &str) {
    let mut lists = resolved.object_props.clone();
    lists.retain_mut(|props| {
        if !is_in(kind, &props.kind) {
            return true;
        }
        let shipped = below.object_props(&props.kind);
        if let Some(shipped) = shipped {
            props.clone_from(shipped);
        }
        shipped.is_some()
    });
    keep(user, below, lists);
}

/// Take `lists` (another file's) over the ones in effect.
pub(super) fn take(
    user: &mut CuiFile,
    resolved: &CuiFile,
    below: &CuiFile,
    lists: Vec<ObjectProps>,
) {
    // What a file says nothing of, at all or at a kind, stays as it is.
    let has_quick = lists.iter().any(|p| p.quick.is_some());
    let has_rollover = lists.iter().any(|p| !p.rollover.is_empty());
    let mut all = resolved.object_props.clone();
    for mut props in lists {
        let silent = props.silent.take();
        if let Some(now) = resolved.object_props_for(&props.kind) {
            if !has_quick || silent == Some(Which::Quick) {
                props.quick.clone_from(&now.quick);
            }
            if !has_rollover || silent == Some(Which::Rollover) {
                props.rollover.clone_from(&now.rollover);
            }
        }
        put(&mut all, props);
    }
    keep(user, below, all);
}

// ── Manage your customizations ─────────────────────────────────────────────

/// The properties the user's lists add to and take from those of `below`:
/// one change for what is so at every kind, then one per kind.
pub(super) fn changes(cui: &Cui, out: &mut Vec<Change>) {
    let (below, user) = (cui.below_user(), cui.user());
    if user.object_props.is_empty() {
        return;
    }
    let catalog = Catalog::new();
    let label = |kind: &str, id: &str| catalog.label(kind, id).to_string();
    let everywhere = changed_everywhere(user, below);
    let everywhere_said = |which: Which| -> Vec<String> {
        let of = everywhere.iter().filter(|(of, ..)| *of == which);
        of.map(|(_, id, on)| said(&label(ALL, id), *on)).collect()
    };
    push(out, ALL, Kind::Modified, |which| {
        (None, everywhere_said(which))
    });
    for now in &user.object_props {
        let was = below.object_props(&now.kind);
        let part = is_part(&now.kind);
        let there = |list: Option<&List>, id: &str| list.is_some_and(|l| l.contains_key(id));
        push(out, &now.kind, kind_of(was.is_some()), |which| {
            let (was, now_list) = (was.and_then(|p| p.list(which)), now.list(which));
            let left_out = (was.is_some() != now_list.is_some()).then(|| {
                if now_list.is_some() {
                    crate::tr!("cui", "props-listed")
                } else {
                    crate::tr!("cui", "props-left-out")
                }
            });
            let ids = ids_of(was, now_list);
            let said = ids
                .filter_map(|id| {
                    let name = label(&now.kind, id);
                    let conditions = (
                        was.and_then(|l| l.get(id)),
                        now_list.and_then(|l| l.get(id)),
                    );
                    // Shown before and now: what the open ones show differs.
                    if let (Some(before), Some(after)) = conditions {
                        let name = format!("{name} ({})", variety_title(false));
                        return (before != after).then(|| said(&name, after != CLOSED));
                    }
                    let on = there(now_list, id);
                    let general =
                        !part && everywhere.iter().any(|(w, i, _)| *w == which && i == id);
                    (on != there(was, id) && !general).then(|| said(&name, on))
                })
                .collect();
            (left_out, said)
        });
    }
}

/// `+ Layer`, or `− Layer` for one no longer shown.
fn said(label: &str, on: bool) -> String {
    format!("{} {label}", if on { '+' } else { '\u{2212}' })
}

/// Add the change at `kind` when `of` has something to say of one of the
/// two places.
fn push(
    out: &mut Vec<Change>,
    kind: &str,
    how: Kind,
    of: impl Fn(Which) -> (Option<String>, Vec<String>),
) {
    let mut props = Vec::new();
    for (which, name) in [
        (Which::Quick, "props-quick"),
        (Which::Rollover, "props-tooltip"),
    ] {
        let (first, mut rest) = of(which);
        rest.splice(0..0, first);
        if !rest.is_empty() {
            props.push(prop(name, Some(String::new()), rest.join(", ")));
        }
    }
    if props.is_empty() {
        return;
    }
    out.push(Change {
        part: Part::ObjectProps(kind.to_string()),
        title: kind_title(kind),
        kind: how,
        positional: false,
        props,
        heading: None,
        children: Vec::new(),
    });
}

/// The properties in either list, each once.
fn ids_of<'l>(a: Option<&'l List>, b: Option<&'l List>) -> impl Iterator<Item = &'l String> {
    let ids: BTreeSet<&String> = a.into_iter().chain(b).flat_map(List::keys).collect();
    ids.into_iter()
}

/// What the user shows, or not, at every kind, that is a change at two of
/// them at least.
fn changed_everywhere(user: &CuiFile, below: &CuiFile) -> Vec<(Which, String, bool)> {
    let mut out = Vec::new();
    for which in [Which::Quick, Which::Rollover] {
        let lists: Vec<_> = user
            .object_props
            .iter()
            .filter(|p| !is_part(&p.kind))
            .filter_map(|p| {
                let was = below.object_props(&p.kind).and_then(|p| p.list(which));
                Some((was, p.list(which)?))
            })
            .collect();
        let ids: BTreeSet<&String> = lists
            .iter()
            .flat_map(|(was, now)| ids_of(*was, Some(now)))
            .collect();
        for id in ids {
            let now = lists.iter().filter(|(_, now)| now.contains_key(id)).count();
            let same = now == 0 || now == lists.len();
            let changed = lists
                .iter()
                .filter(|(was, _)| was.is_some_and(|l| l.contains_key(id)) != (now > 0))
                .count();
            if same && changed > 1 {
                out.push((which, id.clone(), now > 0));
            }
        }
    }
    out
}

/// Take the change at `kind` back: at [`ALL`] only what is so everywhere.
pub(super) fn revert_change(user: &mut CuiFile, below: &CuiFile, kind: &str) {
    let mut lists = std::mem::take(&mut user.object_props);
    user.object_props.clone_from(&lists);
    let everywhere = changed_everywhere(user, below);
    // A kind without a shipped list goes by that of the others again.
    lists.retain(|p| !p.kind.eq_ignore_ascii_case(kind) || below.object_props(kind).is_some());
    for props in &mut lists {
        let shipped = below.object_props(&props.kind);
        if kind == ALL && !is_part(&props.kind) {
            for (which, id, _) in &everywhere {
                if props.list(*which).is_some() {
                    let was = shipped.and_then(|p| p.list(*which)?.get(id));
                    props.set(*which, id, was.map(String::as_str));
                }
            }
        } else if props.kind.eq_ignore_ascii_case(kind) {
            // What is so at every kind stays, as a change of its own.
            let now = std::mem::replace(props, shipped.cloned().unwrap_or_default());
            props.kind.clone_from(&now.kind);
            for (which, id, on) in &everywhere {
                if props.list(*which).is_some() && !is_part(kind) {
                    let was = shipped.and_then(|p| p.list(*which)?.get(id));
                    let condition = was.map_or("", String::as_str);
                    props.set(*which, id, on.then_some(condition));
                }
            }
        }
    }
    keep(user, below, lists);
}

// ── What there is to show ──────────────────────────────────────────────────

/// The properties of one category, by the file's name, each with the name
/// of its row.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Category {
    pub title: String,
    pub rows: Vec<(String, String)>,
}

/// The properties each kind of object has, as the Properties palette lists
/// them.
#[derive(Clone, Debug, Default)]
pub struct Catalog {
    kinds: Vec<(&'static str, Vec<Category>)>,
    groups: Vec<(&'static str, Vec<Category>)>,
}

impl Catalog {
    pub fn new() -> Self {
        let mut all: Vec<(&'static str, Vec<Category>)> = Vec::new();
        for (.., kind) in listed() {
            all.push((kind, categories(kind)));
        }
        let groups = groups()
            .chain(PARTS.map(|(_, name)| name))
            .map(|name| {
                let kinds = kinds_in(name).unwrap_or_default();
                (
                    name,
                    common(&all, |kind| kinds.contains(&kind), kinds.len()),
                )
            })
            .collect();
        all.push((ALL, common(&all, |kind| !is_part(kind), 2)));
        Self { kinds: all, groups }
    }

    /// The properties of `kind`; at [`ALL`] those that more than one kind
    /// has, at a group those that every kind in it has.
    pub fn of(&self, kind: &str) -> &[Category] {
        let kind = variety(kind).0;
        let (list, kind) = match picked_group(kind) {
            Some(group) => (&self.groups, group),
            None => (&self.kinds, kind),
        };
        list.iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(kind))
            .map_or(&[], |(_, categories)| categories)
    }

    pub fn has(&self, kind: &str, id: &str) -> bool {
        self.name(kind, id).is_some()
    }

    fn name(&self, kind: &str, id: &str) -> Option<&str> {
        self.of(kind)
            .iter()
            .flat_map(|category| &category.rows)
            .find(|(row, _)| row == id)
            .map(|(_, name)| name.as_str())
    }

    /// The shown name of property `id` at `kind`: that of its row, else the
    /// file's name.
    pub fn label<'s>(&'s self, kind: &str, id: &'s str) -> &'s str {
        self.name(kind, id).unwrap_or(id)
    }
}

/// The categories of one kind.
fn categories(kind: &str) -> Vec<Category> {
    // A face has the same rows whatever it is of.
    let part = PARTS
        .iter()
        .find(|(part, _)| is_part(kind) && kind.ends_with(part));
    let kind = part.map_or(kind, |(part, _)| part);
    property_catalog::sections_for(kind)
        .into_iter()
        .map(|section| Category {
            rows: section
                .props
                .iter()
                .map(|p| (file_id(p.field).into_owned(), property_label(p).to_string()))
                .collect(),
            title: section.title,
        })
        .collect()
}

/// The properties at least `least` of the kinds that are `within` have, in
/// the categories the first of them has them in.
fn common(
    all: &[(&'static str, Vec<Category>)],
    within: impl Fn(&str) -> bool,
    least: usize,
) -> Vec<Category> {
    let mut count: BTreeMap<&str, usize> = BTreeMap::new();
    let objects = || all.iter().filter(|(kind, _)| within(kind));
    for (_, categories) in objects() {
        for (id, _) in categories.iter().flat_map(|c| &c.rows) {
            *count.entry(id).or_default() += 1;
        }
    }
    let mut out: Vec<Category> = Vec::new();
    let mut taken: BTreeSet<&str> = BTreeSet::new();
    for (_, categories) in objects() {
        for category in categories {
            for (id, name) in &category.rows {
                if count.get(id.as_str()).is_none_or(|n| *n < least) || !taken.insert(id) {
                    continue;
                }
                let row = (id.clone(), name.clone());
                match out.iter_mut().find(|c| c.title == category.title) {
                    Some(into) => into.rows.push(row),
                    None => out.push(Category {
                        title: category.title.clone(),
                        rows: vec![row],
                    }),
                }
            }
        }
    }
    out
}

/// The name of the row of `property`, without the axis when the row stands
/// for a point.
pub fn property_label(property: &Property) -> &str {
    if property_id(property.field) == property.field {
        &property.label
    } else {
        crate::ui::properties::coord_base(&property.label)
    }
}

#[cfg(test)]
#[path = "object_props_tests.rs"]
mod tests;
