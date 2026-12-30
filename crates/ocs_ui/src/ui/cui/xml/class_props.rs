//! The other form customization files have for the properties shown of each
//! kind of object: `QuickPropertiesRoot` and `RolloverTooltipRoot`. There a
//! kind goes by the name of its class and has its whole list; the properties
//! go by their names in the palette.

use std::collections::BTreeMap;

use super::read::elements;
use super::{child_text, Node, Reader};
use crate::ui::cui::object_props::{self as props, List, ObjectProps, Which, OTHER};
use crate::ui::cui::CuiFile;

/// The classes, each with the kind of object it is.
const CLASSES: &[(&str, &str)] = &[
    ("AcDbEntity", OTHER),
    ("AcDb2dPolyline", "2DPOLYLINE"),
    ("AcDb3dPolyline", "3DPOLYLINE"),
    ("AcDb3dSolid", "3DSOLID"),
    ("AcDbFace", "3DFACE"),
    ("AcDbArc", "ARC"),
    ("AcDbAssocArrayPathParameters", "PATHARRAY"),
    ("AcDbAssocArrayPolarParameters", "POLARARRAY"),
    ("AcDbAssocArrayRectangularParameters", "ARRAY"),
    ("AcDbAttributeDefinition", "ATTDEF"),
    ("AcDbBlockReference", "BLOCKREF"),
    ("AcDbBody", "BODY"),
    ("AcDbSmartCenterMarkParameters", "CENTERMARK"),
    ("AcDbSmartCenterLineParameters", "CENTERLINE"),
    ("AcDbCircle", "CIRCLE"),
    ("AcDb2LineAngularDimension", "2LINEANGULARDIMENSION"),
    ("AcDb3PointAngularDimension", "3POINTANGULARDIMENSION"),
    ("AcDbAlignedDimension", "ALIGNEDDIMENSION"),
    ("AcDbArcDimension", "ARCDIMENSION"),
    ("AcDbDiametricDimension", "DIAMETRICDIMENSION"),
    ("AcDbOrdinateDimension", "ORDINATEDIMENSION"),
    ("AcDbRadialDimension", "RADIALDIMENSION"),
    ("AcDbRadialDimensionLarge", "RADIALDIMENSIONLARGE"),
    ("AcDbRotatedDimension", "ROTATEDDIMENSION"),
    ("AcDbEllipse", "ELLIPSE"),
    ("AcDbExternalReference", "XREF"),
    ("AcDbHatch", "HATCH"),
    ("AcDbHelix", "HELIX"),
    ("AcDbLeader", "LEADER"),
    ("AcDbLight", "LIGHT"),
    ("AcDbLine", "LINE"),
    ("AcDbSubDMesh", "MESH"),
    ("AcDbMline", "MLINE"),
    ("AcDbMText", "MTEXT"),
    ("AcDbMLeader", "MULTILEADER"),
    ("AcDbPoint", "POINT"),
    ("AcDbPointCloudEx", "ACDBPOINTCLOUDEX"),
    ("AcDbPolyline", "LWPOLYLINE"),
    ("AcDbRasterImage", "IMAGE"),
    ("AcDbRay", "RAY"),
    ("AcDbRegion", "REGION"),
    ("AcDbSection", "SECTIONOBJECT"),
    ("AcDbSpline", "SPLINE"),
    ("AcDbSurface", "SURFACE"),
    ("AcDbExtrudedSurface", "EXTRUDEDSURFACE"),
    ("AcDbLoftedSurface", "LOFTEDSURFACE"),
    ("AcDbNurbSurface", "NURBSURFACE"),
    ("AcDbPlaneSurface", "PLANESURF"),
    ("AcDbRevolvedSurface", "REVOLVEDSURFACE"),
    ("AcDbSweptSurface", "SWEPTSURFACE"),
    ("AcDbTable", "ACAD_TABLE"),
    ("AcDbText", "TEXT"),
    ("AcDbFcf", "TOLERANCE"),
    ("AcDbViewport", "VIEWPORT"),
    ("AcDbWipeout", "WIPEOUT"),
    ("AcDbXline", "XLINE"),
];

impl<'a, 'input> Reader<'a, 'input> {
    /// Read the lists of `which` from `root`; a class OCS has no kind of
    /// object for is kept, in a root of the same name.
    pub(super) fn class_props(&self, root: Node<'a, 'input>, which: Which, file: &mut CuiFile) {
        // A kind of several classes shows what any of them does.
        let mut found: BTreeMap<&str, List> = BTreeMap::new();
        let mut unknown = String::new();
        for node in elements(root).filter(|node| node.has_tag_name("QuickObjectType")) {
            let class = child_text(node, "QuickClassName");
            let kind = CLASSES
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case(class.trim()));
            let Some((_, kind)) = kind else {
                unknown.push_str(&self.raw(node));
                continue;
            };
            let rows = node
                .descendants()
                .filter(|n| n.has_tag_name("QuickObjectProperty"))
                .map(|n| child_text(n, "Name"))
                .filter(|name| !name.trim().is_empty())
                .map(|name| (props::id_of_name(kind, &name), String::new()));
            found.entry(kind).or_default().extend(rows);
        }
        if !unknown.is_empty() {
            let tag = root.tag_name().name();
            file.extra.push(format!("<{tag}>{unknown}</{tag}>"));
        }
        for (kind, list) in found {
            let at = file
                .object_props
                .iter()
                .position(|p| p.kind.eq_ignore_ascii_case(kind));
            let at = at.unwrap_or_else(|| {
                file.object_props.push(ObjectProps {
                    kind: kind.to_string(),
                    silent: Some(which.other()),
                    ..ObjectProps::default()
                });
                file.object_props.len() - 1
            });
            let props = &mut file.object_props[at];
            props.silent = props.silent.filter(|silent| *silent != which);
            match which {
                Which::Quick => props.quick = Some(list),
                Which::Rollover => props.rollover = list,
            }
        }
        props::sort(&mut file.object_props);
    }
}
