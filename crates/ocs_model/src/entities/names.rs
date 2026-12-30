//! Human-readable and DXF-canonical names for each `EntityType` variant.
//!
//! Two functions because they're used for different audiences:
//!   - `ui_name`  — properties panel / status bar (mixed-case, friendly).
//!   - `dxf_name` — command-line output / file format (uppercase, matches
//!                  the DXF entity record type name).
//!
//! Co-located so adding a new variant only requires updating one file.

use document::EntityType;

/// Mixed-case display name shown to the user in panels, tooltips, etc.
pub fn ui_name(e: &EntityType) -> &'static str {
    match e {
        EntityType::Point(_) => "Point",
        EntityType::Line(line)
            if document::entities::CenterMarkAssociation::read(&line.common.extended_data)
                .is_some() =>
        {
            "Center Mark"
        }
        EntityType::Line(line)
            if document::entities::CenterLineAssociation::read(&line.common.extended_data)
                .is_some() =>
        {
            "Centerline"
        }
        EntityType::Line(_) => "Line",
        EntityType::Circle(_) => "Circle",
        EntityType::Arc(_) => "Arc",
        EntityType::Ellipse(_) => "Ellipse",
        EntityType::Spline(_) => "Spline",
        EntityType::Helix(_) => "Helix",
        EntityType::LwPolyline(polyline)
            if crate::entities::lwpolyline::is_revision_cloud(polyline) =>
        {
            "Revcloud"
        }
        EntityType::LwPolyline(_) => "Polyline",
        EntityType::Polyline(_) => "Polyline",
        EntityType::Polyline2D(_) => "Polyline2D",
        EntityType::Polyline3D(_) => "Polyline3D",
        EntityType::PolyfaceMesh(_) => "PolyfaceMesh",
        EntityType::PolygonMesh(_) => "Polygon Mesh",
        EntityType::Text(_) => "Text",
        EntityType::MText(_) => "MText",
        EntityType::Dimension(_) => "Dimension",
        EntityType::Leader(_) => "Leader",
        EntityType::MultiLeader(_) => "MultiLeader",
        EntityType::Tolerance(_) => "Tolerance",
        EntityType::Insert(_) => "Block Reference",
        EntityType::Block(_) => "Block",
        EntityType::BlockEnd(_) => "Block End",
        EntityType::Hatch(_) => "Hatch",
        EntityType::Solid(_) => "Solid",
        EntityType::Face3D(_) => "3D Face",
        EntityType::Solid3D(_) => "3D Solid",
        EntityType::Region(_) => "Region",
        EntityType::Body(_) => "Body",
        EntityType::Surface(_) => "Surface",
        EntityType::Mesh(_) => "Mesh",
        EntityType::Ray(_) => "Ray",
        EntityType::XLine(_) => "XLine",
        EntityType::MLine(_) => "MLine",
        EntityType::Viewport(_) => "Viewport",
        EntityType::RasterImage(_) => "Raster Image",
        EntityType::Wipeout(_) => "Wipeout",
        EntityType::Underlay(_) => "Underlay",
        EntityType::Shape(_) => "Shape",
        EntityType::Table(_) => "Table",
        EntityType::AttributeDefinition(_) => "Attribute Definition",
        EntityType::AttributeEntity(_) => "Attribute",
        EntityType::Ole2Frame(_) => "OLE Frame",
        EntityType::Light(_) => "Light",
        EntityType::SectionSymbol(_) => "Section Symbol",
        EntityType::ViewBorder(_) => "View Border",
        EntityType::Extended(extended)
            if matches!(
                extended.data,
                document::entities::ExtendedEntityData::SectionObject(_)
            ) =>
        {
            "Section Plane"
        }
        EntityType::Extended(extended)
            if matches!(
                &extended.data,
                document::entities::ExtendedEntityData::Civil(a) if a.dxf_name == "AECC_COGO_POINT"
            ) =>
        {
            "COGO Point"
        }
        EntityType::Extended(_) => "Extended Entity",
        EntityType::Seqend(_) => "Seqend",
        EntityType::Unknown(_) => "Unknown",
    }
}

/// Display name that reports an Unknown/proxy entity's real class instead of
/// the generic "Unknown" — an AEC object (Wall/Door/Window etc.) carries its
/// DXF class name (e.g. "AEC_WALL") title-cased to "Aec Wall". Everything else
/// defers to [`ui_name`]. Falls back to "Unknown" for a class we couldn't name
/// (the numeric `DWG_TYPE_<n>` placeholder).
pub fn ui_name_or_class(e: &EntityType) -> String {
    if let EntityType::Extended(entity) = e {
        if matches!(
            entity.data,
            document::entities::ExtendedEntityData::SectionObject(_)
        ) {
            return "Section Plane".to_string();
        }
        if matches!(
            entity.data,
            document::entities::ExtendedEntityData::PointCloudEx(_)
        ) {
            return "Point Cloud".to_string();
        }
        // The palette names a parcel "Parcel" (measured).
        if crate::entities::civil::is_parcel(e) {
            return "Parcel".to_string();
        }
        return entity.class_name().to_string();
    }
    if let EntityType::Unknown(u) = e {
        let n = u.dxf_name.trim();
        if !n.is_empty() && !n.starts_with("DWG_TYPE_") {
            return n
                .split('_')
                .filter(|w| !w.is_empty())
                .map(|w| {
                    let mut c = w.chars();
                    match c.next() {
                        Some(f) => {
                            f.to_uppercase().collect::<String>() + &c.as_str().to_lowercase()
                        }
                        None => String::new(),
                    }
                })
                .collect::<Vec<_>>()
                .join(" ");
        }
    }
    ui_name(e).to_string()
}

/// Canonical DXF entity type record name (uppercase), as used by AutoCAD's
/// command-line LIST output and the DXF file format. Variants without a
/// well-defined DXF name fall back to "ENTITY".
pub fn dxf_name(e: &EntityType) -> &'static str {
    match e {
        EntityType::Line(_) => "LINE",
        EntityType::Circle(_) => "CIRCLE",
        EntityType::Arc(_) => "ARC",
        EntityType::LwPolyline(_) => "LWPOLYLINE",
        EntityType::Polyline(_) => "POLYLINE",
        EntityType::Polyline2D(_) => "POLYLINE2D",
        EntityType::Polyline3D(_) => "POLYLINE3D",
        EntityType::PolyfaceMesh(_) => "POLYFACEMESH",
        EntityType::PolygonMesh(_) => "POLYGONMESH",
        EntityType::Text(_) => "TEXT",
        EntityType::MText(_) => "MTEXT",
        EntityType::Insert(_) => "INSERT",
        EntityType::Hatch(_) => "HATCH",
        EntityType::Dimension(_) => "DIMENSION",
        EntityType::Viewport(_) => "VIEWPORT",
        EntityType::Spline(_) => "SPLINE",
        EntityType::Helix(_) => "HELIX",
        EntityType::Ellipse(_) => "ELLIPSE",
        EntityType::Point(_) => "POINT",
        EntityType::Ray(_) => "RAY",
        EntityType::XLine(_) => "XLINE",
        EntityType::Face3D(_) => "3DFACE",
        EntityType::Table(_) => "TABLE",
        EntityType::MLine(_) => "MLINE",
        EntityType::RasterImage(_) => "RASTERIMAGE",
        EntityType::Wipeout(_) => "WIPEOUT",
        EntityType::Ole2Frame(_) => "OLE2FRAME",
        EntityType::Underlay(_) => "UNDERLAY",
        EntityType::AttributeDefinition(_) => "ATTDEF",
        EntityType::AttributeEntity(_) => "ATTRIB",
        EntityType::Leader(_) => "LEADER",
        EntityType::MultiLeader(_) => "MULTILEADER",
        EntityType::Tolerance(_) => "TOLERANCE",
        EntityType::Shape(_) => "SHAPE",
        EntityType::Solid(_) => "SOLID",
        EntityType::Solid3D(_) => "3DSOLID",
        EntityType::Region(_) => "REGION",
        EntityType::Body(_) => "BODY",
        EntityType::Surface(_) => "SURFACE",
        EntityType::Mesh(_) => "MESH",
        EntityType::Light(_) => "LIGHT",
        EntityType::SectionSymbol(_) => "SECTIONLINE",
        EntityType::ViewBorder(_) => "DRAWINGVIEW",
        EntityType::Extended(extended)
            if matches!(
                extended.data,
                document::entities::ExtendedEntityData::SectionObject(_)
            ) =>
        {
            "SECTIONOBJECT"
        }
        _ => "ENTITY",
    }
}

/// A block name a user may assign: non-empty, no control characters, none of
/// the symbol-table-reserved characters (`*` marks anonymous blocks, `|`
/// xref-dependent ones; the rest are the DXF symbol-name exclusions).
pub fn valid_block_name(name: &str) -> bool {
    !name.is_empty()
        && !name.chars().any(|c| {
            c.is_control()
                || matches!(
                    c,
                    '<' | '>' | '/' | '\\' | '"' | ':' | ';' | '?' | '*' | '|' | ',' | '=' | '`'
                )
        })
}

/// Why an operation is refused. One [`fmt::Display`] on
/// [`BlockServiceError`] renders the user-facing text, so every path shows
/// exactly the same sentence for the same scenario.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BlockServiceError {
    NotFound(String),
    InvalidName(String),
    NameExists(String),
    Referenced { name: String, count: usize },
    InEditSession(String),
    Protected(String),
}

impl std::fmt::Display for BlockServiceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BlockServiceError::NotFound(name) => write!(f, "block \"{name}\" does not exist"),
            BlockServiceError::InvalidName(message) => f.write_str(message),
            BlockServiceError::NameExists(name) => write!(f, "block \"{name}\" already exists"),
            BlockServiceError::Referenced { name, count } => write!(
                f,
                "block \"{name}\" is referenced {count} time(s) in the drawing and cannot be removed"
            ),
            BlockServiceError::InEditSession(name) => write!(
                f,
                "block \"{name}\" is open in the block editor; close the editor first"
            ),
            BlockServiceError::Protected(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for BlockServiceError {}

/// The name rules the plugin path already applies to block names, now shared
/// by every path: 1-255 characters, no control characters and none of the
/// symbol-table-reserved characters (`*` marks anonymous blocks, `|`
/// xref-dependent ones; the rest are the DXF symbol-name exclusions). Names
/// are trimmed. Matching a name against the table is case-insensitive
/// (`Table::get` normalises to upper case).
pub fn validate_block_name(raw: &str) -> Result<String, BlockServiceError> {
    let name = raw.trim();
    if name.is_empty() {
        return Err(BlockServiceError::InvalidName(
            "a block name cannot be empty".to_owned(),
        ));
    }
    if name.chars().count() > 255 {
        return Err(BlockServiceError::InvalidName(
            "a block name is limited to 255 characters".to_owned(),
        ));
    }
    if let Some(bad) = name
        .chars()
        .find(|c| "<>/\\\":;?*|,=`".contains(*c) || c.is_control())
    {
        return Err(BlockServiceError::InvalidName(format!(
            "a block name cannot contain {bad:?}"
        )));
    }
    Ok(name.to_owned())
}
