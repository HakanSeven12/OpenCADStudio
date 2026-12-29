//! Drawing views of the 3D model on a layout, as drawing views are commonly made:
//! VIEWBASE (a base view and its projected views), VIEWPROJ (more projected views of a view),
//! VIEWSECTION (a full section through a view), VIEWDETAIL (an enlarged detail of a circled
//! part of a view; `viewport_details` has the one of a viewport or the model), VIEWUPDATE (regenerate the views after the model changed) and
//! VIEWUPDATEAUTO (regenerate them on their own when a layout opens).
//!
//! A view is an INSERT on the layout of a block that holds its 2D geometry: the visible edges
//! (layer MD_Visible), the hidden edges (MD_Hidden, dashed), the section hatch (MD_Hatch) and
//! its label (MD_Annotation). The INSERT carries the view's definition as XDATA
//! ([`APP`]): the direction it looks, the model point at its insertion point, its scale and the
//! solids it shows, so VIEWUPDATE can draw it again from the model. The geometry comes from the
//! kernel's exact hidden-line projection ([`ocs_solid::model::projected_view`]); a section cuts
//! the solids with [`ocs_solid::model::slice`] and hatches the exact plane section
//! ([`ocs_solid::model::plane_section`]). A detail draws its parent's projection at its own
//! scale and keeps what lies inside its circle.

use std::fmt::Write as _;
use std::hash::Hasher as _;

use document::types::{Color, LineWeight, Vector2, Vector3};
use document::xdata::{ExtendedDataRecord, XDataValue};
use document::{EntityType, Handle};
use glam::{DVec2, DVec3};
use iced::Task;
use ocs_solid::model::{r, Brep};

use super::{Message, OpenCADStudio};
use crate::command::{CadCommand, CmdOption, CmdResult};

/// The XDATA application of a drawing view's INSERT.
pub(crate) const APP: &str = "OCS_DRAWVIEW";
const LAYER_VISIBLE: &str = "MD_Visible";
const LAYER_HIDDEN: &str = "MD_Hidden";
const LAYER_HATCH: &str = "MD_Hatch";
const LAYER_ANNOTATION: &str = "MD_Annotation";
const HIDDEN_LINETYPE: &str = "HIDDEN2";
const CUT_LINETYPE: &str = "CENTER2";
/// The drawing variable that remembers the projection type (`FIRST` or `THIRD`).
const PROJECTION_VARIABLE: &str = "OCSVIEWPROJECTION";
/// The drawing variable for automatic updates (`1` on, `0` off). On when absent.
const AUTO_VARIABLE: &str = "OCSVIEWUPDATEAUTO";
/// Section identifiers, skipping the letters easily misread on a drawing (I, O, Q, S, X and Z).
const LABELS: &[&str] = &[
    "A", "B", "C", "D", "E", "F", "G", "H", "J", "K", "L", "M", "N", "P", "R", "T", "U", "V", "W",
    "Y",
];
/// The standard scales offered as a default, largest first (paper units per model unit).
const STANDARD_SCALES: &[f64] = &[
    10.0, 5.0, 2.0, 1.0, 0.5, 0.2, 0.1, 0.05, 0.04, 0.02, 0.01, 0.005, 0.004, 0.002, 0.001, 0.0005,
    0.0002,
];
/// Paper heights of the annotation, in paper units.
const LABEL_HEIGHT: f64 = 3.5;
const SCALE_HEIGHT: f64 = 2.5;
const LETTER_HEIGHT: f64 = 5.0;

// ---------------------------------------------------------------------------------------------
// The definition of a view
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ViewKind {
    Base,
    Projected,
    Section,
    /// The cutting-plane line of a section, drawn on the section's parent view.
    Cut,
    /// An enlarged detail of a circled part of its parent view.
    Detail,
    /// The circle and letter of a detail, drawn on the detail's parent view.
    Mark,
}

impl ViewKind {
    fn code(self) -> &'static str {
        match self {
            ViewKind::Base => "BASE",
            ViewKind::Projected => "PROJ",
            ViewKind::Section => "SECTION",
            ViewKind::Cut => "CUT",
            ViewKind::Detail => "DETAIL",
            ViewKind::Mark => "MARK",
        }
    }

    /// Whether this is a marking drawn on another view (a cutting line or a detail's circle)
    /// rather than a view of the model.
    pub(crate) fn is_marking(self) -> bool {
        matches!(self, ViewKind::Cut | ViewKind::Mark)
    }

    /// The kind of view a marking belongs to.
    fn marked(self) -> Option<ViewKind> {
        match self {
            ViewKind::Cut => Some(ViewKind::Section),
            ViewKind::Mark => Some(ViewKind::Detail),
            _ => None,
        }
    }
    fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "BASE" => ViewKind::Base,
            "PROJ" => ViewKind::Projected,
            "SECTION" => ViewKind::Section,
            "CUT" => ViewKind::Cut,
            "DETAIL" => ViewKind::Detail,
            "MARK" => ViewKind::Mark,
            _ => return None,
        })
    }
}

/// How a view looks at the model: screen `x` and `y`, and the direction of sight `d`
/// (`y = x × d`, all unit and square to each other).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Frame {
    pub x: DVec3,
    pub y: DVec3,
    pub d: DVec3,
}

impl Frame {
    /// The view along `d` with `up` up the screen, the way the hidden-line kernel builds it.
    pub fn looking(d: DVec3, up: DVec3) -> Option<Frame> {
        let d = d.try_normalize()?;
        let x = d.cross(up).try_normalize()?;
        Some(Frame {
            x,
            y: x.cross(d),
            d,
        })
    }

    /// The paper offset of model point `p` in a view at `scale` whose insertion point shows
    /// `anchor`.
    pub fn paper(&self, p: DVec3, anchor: DVec3, scale: f64) -> DVec2 {
        let q = p - anchor;
        DVec2::new(q.dot(self.x), q.dot(self.y)) * scale
    }

    /// The model direction of paper direction `v` in this view.
    pub fn model_dir(&self, v: DVec2) -> DVec3 {
        self.x * v.x + self.y * v.y
    }
}

/// The named orientations of a base view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Orientation {
    Front,
    Top,
    Bottom,
    Left,
    Right,
    Back,
    SouthWest,
    SouthEast,
    NorthEast,
    NorthWest,
}

impl Orientation {
    const ALL: [Orientation; 10] = [
        Orientation::Front,
        Orientation::Top,
        Orientation::Bottom,
        Orientation::Left,
        Orientation::Right,
        Orientation::Back,
        Orientation::SouthWest,
        Orientation::SouthEast,
        Orientation::NorthEast,
        Orientation::NorthWest,
    ];

    fn name(self) -> &'static str {
        match self {
            Orientation::Front => "Front",
            Orientation::Top => "Top",
            Orientation::Bottom => "Bottom",
            Orientation::Left => "Left",
            Orientation::Right => "Right",
            Orientation::Back => "Back",
            Orientation::SouthWest => "SW isometric",
            Orientation::SouthEast => "SE isometric",
            Orientation::NorthEast => "NE isometric",
            Orientation::NorthWest => "NW isometric",
        }
    }

    fn keyword(self) -> &'static str {
        match self {
            Orientation::Front => "F",
            Orientation::Top => "T",
            Orientation::Bottom => "B",
            Orientation::Left => "L",
            Orientation::Right => "R",
            Orientation::Back => "BA",
            Orientation::SouthWest => "SW",
            Orientation::SouthEast => "SE",
            Orientation::NorthEast => "NE",
            Orientation::NorthWest => "NW",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "F" | "FRONT" => Orientation::Front,
            "T" | "TOP" => Orientation::Top,
            "B" | "BOTTOM" => Orientation::Bottom,
            "L" | "LEFT" => Orientation::Left,
            "R" | "RIGHT" => Orientation::Right,
            "BA" | "BACK" => Orientation::Back,
            "SW" => Orientation::SouthWest,
            "SE" => Orientation::SouthEast,
            "NE" => Orientation::NorthEast,
            "NW" => Orientation::NorthWest,
            _ => return None,
        })
    }

    fn is_isometric(self) -> bool {
        matches!(
            self,
            Orientation::SouthWest
                | Orientation::SouthEast
                | Orientation::NorthEast
                | Orientation::NorthWest
        )
    }

    /// The frame of the orientation in the world: the viewpoints of the preset views (VIEW Front, Top, SE isometric, ...).
    pub fn frame(self) -> Frame {
        let (d, up) = match self {
            Orientation::Front => (DVec3::Y, DVec3::Z),
            Orientation::Top => (-DVec3::Z, DVec3::Y),
            Orientation::Bottom => (DVec3::Z, -DVec3::Y),
            Orientation::Left => (DVec3::X, DVec3::Z),
            Orientation::Right => (-DVec3::X, DVec3::Z),
            Orientation::Back => (-DVec3::Y, DVec3::Z),
            // Viewpoints (-1,-1,1), (1,-1,1), (1,1,1), (-1,1,1): the sight is towards the origin.
            Orientation::SouthWest => (DVec3::new(1.0, 1.0, -1.0), DVec3::Z),
            Orientation::SouthEast => (DVec3::new(-1.0, 1.0, -1.0), DVec3::Z),
            Orientation::NorthEast => (DVec3::new(-1.0, -1.0, -1.0), DVec3::Z),
            Orientation::NorthWest => (DVec3::new(1.0, -1.0, -1.0), DVec3::Z),
        };
        Frame::looking(d, up).expect("preset views are well formed")
    }
}

/// The frame of a view folded out of `parent` towards paper direction `toward` (a unit vector
/// away from the parent; `along` the paper direction square to it): the projection of
/// orthographic and auxiliary views and of sections. The paper direction `along` keeps the
/// model direction it has in the parent; moving `toward` on paper goes into the parent's
/// depth in third-angle projection and out of it in first-angle projection.
pub(crate) fn folded_frame(parent: &Frame, toward: DVec2, first_angle: bool) -> Option<Frame> {
    let toward = toward.try_normalize()?;
    let along = DVec2::new(-toward.y, toward.x);
    let u = parent.model_dir(along);
    let w = if first_angle { -parent.d } else { parent.d };
    // Paper x and y written in (along, toward).
    let x = u * along.x + w * toward.x;
    let y = u * along.y + w * toward.y;
    let d = y.cross(x).try_normalize()?;
    Some(Frame {
        x: x.try_normalize()?,
        y: y.try_normalize()?,
        d,
    })
}

/// The isometric frame of a view placed diagonally from `parent` in paper direction
/// (`sx`, `sy`): seen from that corner, in front of the parent.
pub(crate) fn corner_frame(parent: &Frame, sx: f64, sy: f64) -> Option<Frame> {
    let d = -parent.x * sx - parent.y * sy + parent.d;
    Frame::looking(d, parent.y)
}

/// The paper direction of a projected view placed at offset `offset` from its parent: one of
/// the eight compass directions.
fn compass(offset: DVec2) -> Option<(i32, i32)> {
    if offset.length() < 1e-9 {
        return None;
    }
    let angle = offset.y.atan2(offset.x).to_degrees();
    let sector = ((angle + 22.5).rem_euclid(360.0) / 45.0).floor() as i32;
    Some(match sector {
        0 => (1, 0),
        1 => (1, 1),
        2 => (0, 1),
        3 => (-1, 1),
        4 => (-1, 0),
        5 => (-1, -1),
        6 => (0, -1),
        _ => (1, -1),
    })
}

/// The definition of a drawing view, kept on its INSERT.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ViewSpec {
    pub kind: ViewKind,
    pub id: u32,
    /// The view this one was projected from or cut through; 0 for a base view.
    pub parent: u32,
    pub frame: Frame,
    /// The model point at the INSERT's insertion point.
    pub anchor: DVec3,
    /// Paper units per model unit.
    pub scale: f64,
    pub hidden: bool,
    pub first_angle: bool,
    /// The model-space solids shown; empty for all of them.
    pub sources: Vec<Handle>,
    /// A section's cutting plane: a point on it (its normal is the frame's sight).
    pub cut_origin: DVec3,
    /// A section's cutting line on its parent, as model points (a section and its cut line);
    /// for a detail and its mark, the circle's centre and a point on the circle.
    pub cut_ends: [DVec3; 2],
    /// A section's or a detail's identifier ("A").
    pub label: String,
    /// The section a cut line belongs to, or the detail a mark belongs to.
    pub section: u32,
    /// A fingerprint of the solids, or of the IFC file, the view was last drawn from.
    pub fingerprint: u64,
    /// The IFC file shown instead of solids.
    pub ifc: Option<IfcSource>,
}

impl ViewSpec {
    fn new(kind: ViewKind, frame: Frame, anchor: DVec3, scale: f64) -> Self {
        Self {
            kind,
            id: 0,
            parent: 0,
            frame,
            anchor,
            scale,
            hidden: true,
            first_angle: true,
            sources: Vec::new(),
            cut_origin: DVec3::ZERO,
            cut_ends: [DVec3::ZERO; 2],
            label: String::new(),
            section: 0,
            fingerprint: 0,
            ifc: None,
        }
    }

    /// Drawn size against real size: the scale as it is written on the sheet. Solids are
    /// drawn in the units of the paper; an IFC model has a size of its own.
    pub fn ratio(&self) -> f64 {
        self.scale / self.scale_of(1.0)
    }

    /// The [`Self::scale`] of a view like this one drawn at `ratio`.
    pub fn scale_of(&self, ratio: f64) -> f64 {
        ratio * self.ifc.as_ref().map_or(1.0, |ifc| ifc.paper / ifc.unit)
    }

    /// The corners of an IFC view's model.
    fn corners(&self) -> Vec<DVec3> {
        self.ifc.as_ref().map(IfcSource::corners).unwrap_or_default()
    }

    /// The definition as XDATA: `key=value` strings, each well under the 255 characters a
    /// DWG string holds.
    pub fn to_xdata(&self) -> ExtendedDataRecord {
        let mut record = ExtendedDataRecord::new(APP);
        let mut push = |key: &str, value: String| {
            record.add_value(XDataValue::String(format!("{key}={value}")));
        };
        let v = |p: DVec3| format!("{:.17e},{:.17e},{:.17e}", p.x, p.y, p.z);
        push("V", "1".into());
        let prefix = if self.ifc.is_some() { ifc::KIND_PREFIX } else { "" };
        push("KIND", format!("{prefix}{}", self.kind.code()));
        push("ID", self.id.to_string());
        push("PARENT", self.parent.to_string());
        push("X", v(self.frame.x));
        push("Y", v(self.frame.y));
        push("D", v(self.frame.d));
        push("ANCHOR", v(self.anchor));
        push("SCALE", format!("{:.17e}", self.scale));
        push("HIDDEN", u8::from(self.hidden).to_string());
        push(
            "PROJ",
            if self.first_angle { "FIRST" } else { "THIRD" }.into(),
        );
        push("CUTO", v(self.cut_origin));
        push("CUTA", v(self.cut_ends[0]));
        push("CUTB", v(self.cut_ends[1]));
        push("LABEL", self.label.clone());
        push("SECTION", self.section.to_string());
        push("FP", format!("{:016x}", self.fingerprint));
        // Source handles, a few per string.
        for chunk in self.sources.chunks(12) {
            let list: Vec<String> = chunk.iter().map(|h| format!("{:X}", h.value())).collect();
            push("SRC", list.join(","));
        }
        if let Some(ifc) = &self.ifc {
            ifc.write(&mut push);
        }
        record
    }

    pub fn from_xdata(record: &ExtendedDataRecord) -> Option<Self> {
        let mut spec = ViewSpec::new(ViewKind::Base, Orientation::Front.frame(), DVec3::ZERO, 1.0);
        let mut seen_kind = false;
        let mut seen = (false, false, false, false, false);
        let vec = |text: &str| -> Option<DVec3> {
            let mut parts = text.split(',').map(|n| n.trim().parse::<f64>().ok());
            let p = DVec3::new(parts.next()??, parts.next()??, parts.next()??);
            (parts.next().is_none() && p.is_finite()).then_some(p)
        };
        for value in &record.values {
            let XDataValue::String(text) = value else {
                continue;
            };
            let Some((key, value)) = text.split_once('=') else {
                continue;
            };
            match key {
                "KIND" => {
                    let known = value.strip_prefix(ifc::KIND_PREFIX);
                    if known.is_some() {
                        spec.ifc = Some(IfcSource::new());
                    }
                    spec.kind = ViewKind::parse(known.unwrap_or(value))?;
                    seen_kind = true;
                }
                "ID" => spec.id = value.parse().ok()?,
                "PARENT" => spec.parent = value.parse().ok()?,
                "X" => {
                    spec.frame.x = vec(value)?;
                    seen.0 = true;
                }
                "Y" => {
                    spec.frame.y = vec(value)?;
                    seen.1 = true;
                }
                "D" => {
                    spec.frame.d = vec(value)?;
                    seen.2 = true;
                }
                "ANCHOR" => {
                    spec.anchor = vec(value)?;
                    seen.3 = true;
                }
                "SCALE" => {
                    spec.scale = value.parse().ok()?;
                    seen.4 = true;
                }
                "HIDDEN" => spec.hidden = value == "1",
                "PROJ" => spec.first_angle = value != "THIRD",
                "CUTO" => spec.cut_origin = vec(value)?,
                "CUTA" => spec.cut_ends[0] = vec(value)?,
                "CUTB" => spec.cut_ends[1] = vec(value)?,
                "LABEL" => spec.label = value.to_string(),
                "SECTION" => spec.section = value.parse().ok()?,
                "FP" => spec.fingerprint = u64::from_str_radix(value, 16).unwrap_or(0),
                "SRC" => {
                    for part in value.split(',').filter(|p| !p.is_empty()) {
                        spec.sources
                            .push(Handle::new(u64::from_str_radix(part, 16).ok()?));
                    }
                }
                _ => {
                    if let Some(ifc) = &mut spec.ifc {
                        ifc.read(key, value, &vec)?;
                    }
                }
            }
        }
        if spec.ifc.as_ref().is_some_and(|ifc| ifc.path.is_empty()) {
            return None;
        }
        let complete = seen_kind && seen.0 && seen.1 && seen.2 && seen.3 && seen.4;
        (complete && spec.scale.is_finite() && spec.scale > 0.0 && spec.id > 0).then_some(spec)
    }
}

/// A scale as it is written on a drawing: `1:10`, `2:1`.
pub(crate) fn scale_text(scale: f64) -> String {
    let fmt = |n: f64| {
        let rounded = (n * 1000.0).round() / 1000.0;
        if (rounded - rounded.round()).abs() < 1e-9 {
            format!("{}", rounded.round() as i64)
        } else {
            format!("{rounded}")
        }
    };
    if scale >= 1.0 {
        format!("{}:1", fmt(scale))
    } else {
        format!("1:{}", fmt(1.0 / scale))
    }
}

/// A typed scale: `1:10`, `2:1`, `1/10` (worked out by the command line) or a factor.
pub(crate) fn parse_scale(text: &str) -> Option<f64> {
    let text = text.trim();
    let value = if let Some((a, b)) = text.split_once(':') {
        let (a, b): (f64, f64) = (a.trim().parse().ok()?, b.trim().parse().ok()?);
        if b == 0.0 {
            return None;
        }
        a / b
    } else if let Some((a, b)) = text.split_once('/') {
        let (a, b): (f64, f64) = (a.trim().parse().ok()?, b.trim().parse().ok()?);
        if b == 0.0 {
            return None;
        }
        a / b
    } else {
        text.parse().ok()?
    };
    (value.is_finite() && value > 0.0).then_some(value)
}

/// The largest standard scale at which a view `size` (model units) fits in `room` (paper).
pub(crate) fn default_scale(size: DVec2, room: DVec2) -> f64 {
    STANDARD_SCALES
        .iter()
        .copied()
        .find(|s| size.x * s <= room.x && size.y * s <= room.y)
        .unwrap_or(*STANDARD_SCALES.last().unwrap())
}

// ---------------------------------------------------------------------------------------------
// Geometry
// ---------------------------------------------------------------------------------------------

/// `curve`, a curve on the screen plane (z = 0), moved by `-shift` and scaled by `scale`.
fn screen_curve(curve: &r::Curve, shift: DVec2, scale: f64) -> Option<r::Curve> {
    let p = |q: [f64; 3]| [(q[0] - shift.x) * scale, (q[1] - shift.y) * scale, 0.0];
    Some(match curve {
        r::Curve::Line { start, end } => r::Curve::Line {
            start: p(*start),
            end: p(*end),
        },
        r::Curve::Circle { frame, radius } => r::Curve::Circle {
            frame: r::Frame {
                origin: p(frame.origin),
                x_axis: frame.x_axis,
                y_axis: frame.y_axis,
            },
            radius: radius * scale,
        },
        r::Curve::Ellipse { frame, radii } => r::Curve::Ellipse {
            frame: r::Frame {
                origin: p(frame.origin),
                x_axis: frame.x_axis,
                y_axis: frame.y_axis,
            },
            radii: [radii[0] * scale, radii[1] * scale],
        },
        r::Curve::Polyline { points } => r::Curve::Polyline {
            points: points.iter().map(|q| p(*q)).collect(),
        },
        r::Curve::Spline { knots, points } => r::Curve::Spline {
            knots: knots.clone(),
            points: points.iter().map(|q| p(*q)).collect(),
        },
        r::Curve::RationalSpline { knots, homogeneous } => r::Curve::RationalSpline {
            knots: knots.clone(),
            homogeneous: homogeneous
                .iter()
                .map(|h| {
                    [
                        (h[0] - shift.x * h[3]) * scale,
                        (h[1] - shift.y * h[3]) * scale,
                        0.0,
                        h[3],
                    ]
                })
                .collect(),
        },
        r::Curve::SurfaceIntersection { leader, .. } => return screen_curve(leader, shift, scale),
    })
}

/// `curve` in model space, put on the paper of a view: on its screen, moved so `anchor` is at
/// the origin and scaled. Exact for lines, splines and for circles and ellipses whose plane
/// faces the view (a section's curves); `None` for a curve that would not stay a circle.
fn paper_curve(curve: &r::Curve, frame: &Frame, anchor: DVec3, scale: f64) -> Option<r::Curve> {
    let point = |q: [f64; 3]| {
        let v = frame.paper(DVec3::from_array(q), anchor, scale);
        [v.x, v.y, 0.0]
    };
    let dir = |q: [f64; 3]| {
        let q = DVec3::from_array(q);
        [q.dot(frame.x), q.dot(frame.y), 0.0]
    };
    Some(match curve {
        r::Curve::Line { start, end } => r::Curve::Line {
            start: point(*start),
            end: point(*end),
        },
        r::Curve::Circle { frame: f, radius } => {
            let normal = DVec3::from_array(f.x_axis)
                .cross(DVec3::from_array(f.y_axis))
                .try_normalize()?;
            if normal.dot(frame.d).abs() < 1.0 - 1e-9 {
                return None;
            }
            r::Curve::Circle {
                frame: r::Frame {
                    origin: point(f.origin),
                    x_axis: dir(f.x_axis),
                    y_axis: dir(f.y_axis),
                },
                radius: radius * scale,
            }
        }
        r::Curve::Ellipse { frame: f, radii } => {
            let normal = DVec3::from_array(f.x_axis)
                .cross(DVec3::from_array(f.y_axis))
                .try_normalize()?;
            if normal.dot(frame.d).abs() < 1.0 - 1e-9 {
                return None;
            }
            r::Curve::Ellipse {
                frame: r::Frame {
                    origin: point(f.origin),
                    x_axis: dir(f.x_axis),
                    y_axis: dir(f.y_axis),
                },
                radii: [radii[0] * scale, radii[1] * scale],
            }
        }
        r::Curve::Polyline { points } => r::Curve::Polyline {
            points: points.iter().map(|q| point(*q)).collect(),
        },
        r::Curve::Spline { knots, points } => r::Curve::Spline {
            knots: knots.clone(),
            points: points.iter().map(|q| point(*q)).collect(),
        },
        r::Curve::RationalSpline { knots, homogeneous } => r::Curve::RationalSpline {
            knots: knots.clone(),
            homogeneous: homogeneous
                .iter()
                .map(|h| {
                    let w = h[3];
                    let q = DVec3::new(h[0], h[1], h[2]) - frame_anchor_w(anchor, w);
                    [q.dot(frame.x) * scale, q.dot(frame.y) * scale, 0.0, w]
                })
                .collect(),
        },
        r::Curve::SurfaceIntersection { leader, .. } => {
            return paper_curve(leader, frame, anchor, scale)
        }
    })
}

fn frame_anchor_w(anchor: DVec3, w: f64) -> DVec3 {
    anchor * w
}

/// A drawn piece of boundary on the paper, for chaining a hatch's loops: its points from start
/// to end and the bulge of each step (0 for straight steps).
#[derive(Clone, Debug)]
struct Run {
    points: Vec<DVec2>,
    bulges: Vec<f64>,
}

impl Run {
    fn reversed(&self) -> Run {
        let mut points = self.points.clone();
        points.reverse();
        let mut bulges: Vec<f64> = self.bulges.iter().map(|b| -b).collect();
        bulges.reverse();
        Run { points, bulges }
    }
}

/// A paper curve (z = 0) over `span` as a run: exact for lines and arcs, finely sampled
/// otherwise.
fn curve_run(curve: &r::Curve, span: [f64; 2]) -> Option<Run> {
    let at = |t: f64| ocs_solid::geometry::point_on(curve, t).map(|p| DVec2::new(p[0], p[1]));
    match curve {
        r::Curve::Line { .. } => Some(Run {
            points: vec![at(span[0])?, at(span[1])?],
            bulges: vec![0.0],
        }),
        r::Curve::Circle { frame, .. } => {
            // Counter-clockwise on paper when the circle's own frame is.
            let ccw = frame.x_axis[0] * frame.y_axis[1] - frame.x_axis[1] * frame.y_axis[0] > 0.0;
            let sweep = span[1] - span[0];
            // Arcs of at most a half turn each, so every bulge stays finite.
            let pieces = ((sweep.abs() / std::f64::consts::PI).ceil() as usize).max(1);
            let mut points = Vec::with_capacity(pieces + 1);
            let mut bulges = Vec::with_capacity(pieces);
            for k in 0..=pieces {
                points.push(at(span[0] + sweep * k as f64 / pieces as f64)?);
            }
            let step = sweep / pieces as f64;
            let bulge = (step / 4.0).tan() * if ccw { 1.0 } else { -1.0 };
            bulges.resize(pieces, bulge);
            Some(Run { points, bulges })
        }
        _ => {
            let samples = ocs_solid::geometry::points_on(curve, span, 96)?;
            let points: Vec<DVec2> = samples.iter().map(|p| DVec2::new(p[0], p[1])).collect();
            let bulges = vec![0.0; points.len().saturating_sub(1)];
            Some(Run { points, bulges })
        }
    }
}

/// Closed loops chained from `runs` whose ends meet within `tolerance`; runs that close no loop
/// are left out.
fn chain_loops(mut runs: Vec<Run>, tolerance: f64) -> Vec<Run> {
    let mut loops = Vec::new();
    while let Some(first) = runs.pop() {
        let mut current = first;
        loop {
            let start = current.points[0];
            let end = *current.points.last().unwrap();
            if end.distance(start) <= tolerance && current.points.len() > 2 {
                current.points.pop();
                loops.push(current);
                break;
            }
            let next = runs.iter().position(|run| {
                run.points[0].distance(end) <= tolerance
                    || run.points.last().unwrap().distance(end) <= tolerance
            });
            let Some(index) = next else {
                break;
            };
            let run = runs.swap_remove(index);
            let run = if run.points[0].distance(end) <= tolerance {
                run
            } else {
                run.reversed()
            };
            current.points.extend_from_slice(&run.points[1..]);
            current.bulges.extend_from_slice(&run.bulges);
        }
    }
    loops
}

/// A screen curve (z = 0) turned counter-clockwise on the screen: a circle or an ellipse
/// whose frame runs clockwise gets its y axis reversed and its span mirrored, so it becomes an
/// ordinary arc (normal +Z) over the same points.
fn upright(curve: r::Curve, span: [f64; 2]) -> (r::Curve, [f64; 2]) {
    let turn =
        |frame: &r::Frame| frame.x_axis[0] * frame.y_axis[1] - frame.x_axis[1] * frame.y_axis[0];
    let flip = |frame: r::Frame| r::Frame {
        y_axis: [-frame.y_axis[0], -frame.y_axis[1], -frame.y_axis[2]],
        ..frame
    };
    match curve {
        r::Curve::Circle { frame, radius } if turn(&frame) < 0.0 => (
            r::Curve::Circle {
                frame: flip(frame),
                radius,
            },
            [-span[1], -span[0]],
        ),
        r::Curve::Ellipse { frame, radii } if turn(&frame) < 0.0 => (
            r::Curve::Ellipse {
                frame: flip(frame),
                radii,
            },
            [-span[1], -span[0]],
        ),
        other => (other, span),
    }
}

/// The projected curves as lines, arcs, circles and ellipses wherever they are exactly that
/// (the kernel draws seen circles as rational quadratic pieces), the pieces of one circle or
/// ellipse joined where they meet.
fn merged_arcs(curves: &[(r::Curve, [f64; 2])]) -> Vec<(r::Curve, [f64; 2])> {
    let tau = std::f64::consts::TAU;
    let mut plain = Vec::new();
    // Conic pieces by their conic: (curve, spans).
    let mut conics: Vec<(r::Curve, Vec<[f64; 2]>)> = Vec::new();
    let key_close = |a: &r::Curve, b: &r::Curve| -> bool {
        let near = |p: [f64; 3], q: [f64; 3]| {
            DVec3::from_array(p).distance(DVec3::from_array(q))
                <= 1e-9 * (1.0 + DVec3::from_array(p).length())
        };
        match (a, b) {
            (
                r::Curve::Circle {
                    frame: f,
                    radius: r1,
                },
                r::Curve::Circle {
                    frame: g,
                    radius: r2,
                },
            ) => near(f.origin, g.origin) && (r1 - r2).abs() <= 1e-9 * (1.0 + r1.abs()),
            (
                r::Curve::Ellipse {
                    frame: f,
                    radii: a1,
                },
                r::Curve::Ellipse {
                    frame: g,
                    radii: a2,
                },
            ) => {
                near(f.origin, g.origin)
                    && near(f.x_axis, g.x_axis)
                    && near(f.y_axis, g.y_axis)
                    && (a1[0] - a2[0]).abs() <= 1e-9 * (1.0 + a1[0].abs())
                    && (a1[1] - a2[1]).abs() <= 1e-9 * (1.0 + a1[1].abs())
            }
            _ => false,
        }
    };
    for (curve, span) in curves {
        let (curve, span) = ocs_solid::model::simplified_span(curve, *span);
        let (curve, span) = upright(curve, span);
        match &curve {
            r::Curve::Circle { .. } | r::Curve::Ellipse { .. } => {
                // Circles share one frame orientation (x along screen x) so their spans compare.
                let (curve, span) = match curve {
                    r::Curve::Circle { frame, radius } => {
                        let angle = frame.x_axis[1].atan2(frame.x_axis[0]);
                        let frame = r::Frame {
                            origin: frame.origin,
                            x_axis: [1.0, 0.0, 0.0],
                            y_axis: [0.0, 1.0, 0.0],
                        };
                        (
                            r::Curve::Circle { frame, radius },
                            [span[0] + angle, span[1] + angle],
                        )
                    }
                    other => (other, span),
                };
                match conics.iter_mut().find(|(c, _)| key_close(c, &curve)) {
                    Some((_, spans)) => spans.push(span),
                    None => conics.push((curve, vec![span])),
                }
            }
            _ => plain.push((curve, span)),
        }
    }
    for (curve, spans) in conics {
        // Normalise each span to start in [0, 2π), sort, and join those that meet.
        let mut spans: Vec<[f64; 2]> = spans
            .into_iter()
            .map(|[a, b]| {
                let shift = a.rem_euclid(tau) - a;
                [a + shift, b + shift]
            })
            .collect();
        spans.sort_by(|a, b| a[0].total_cmp(&b[0]));
        let mut joined: Vec<[f64; 2]> = Vec::new();
        for span in spans {
            match joined.last_mut() {
                Some(last) if (span[0] - last[1]).abs() <= 1e-9 => last[1] = last[1].max(span[1]),
                _ => joined.push(span),
            }
        }
        // The last one may run on into the first across 0.
        if joined.len() > 1 {
            let first = joined[0];
            let last = *joined.last().unwrap();
            if (last[1] - (first[0] + tau)).abs() <= 1e-9 {
                joined.pop();
                joined[0] = [last[0] - tau, first[1]];
            }
        }
        for span in joined {
            let span = if span[1] - span[0] >= tau - 1e-9 {
                [0.0, tau]
            } else {
                span
            };
            plain.push((curve.clone(), span));
        }
    }
    plain
}

/// A detail's circle on its own paper: the centre (around the insertion point) and the radius.
pub(crate) fn detail_circle(spec: &ViewSpec) -> (DVec2, f64) {
    let centre = spec.frame.paper(spec.cut_ends[0], spec.anchor, spec.scale);
    let radius = spec.cut_ends[0].distance(spec.cut_ends[1]) * spec.scale;
    (centre, radius)
}

/// The parts of `span` over which paper curve `curve` (z = 0) lies inside the circle of
/// `radius` round `centre`, in order. Exact for lines and circles; other curves are sampled
/// finely and their crossings found by halving.
pub(crate) fn inside_circle(
    curve: &r::Curve,
    span: [f64; 2],
    centre: DVec2,
    radius: f64,
) -> Vec<[f64; 2]> {
    let tau = std::f64::consts::TAU;
    let at = |t: f64| ocs_solid::geometry::point_on(curve, t).map(|p| DVec2::new(p[0], p[1]));
    let inside = |p: DVec2| p.distance(centre) <= radius;
    let tiny = 1e-12 * (1.0 + (span[1] - span[0]).abs());
    match curve {
        r::Curve::Line { .. } => {
            let (Some(p), Some(q)) = (at(span[0]), at(span[1])) else {
                return Vec::new();
            };
            let d = q - p;
            let a = d.length_squared();
            if a < 1e-24 {
                return if inside(p) { vec![span] } else { Vec::new() };
            }
            let f = p - centre;
            let b = 2.0 * d.dot(f);
            let c = f.length_squared() - radius * radius;
            let disc = b * b - 4.0 * a * c;
            if disc <= 0.0 {
                return Vec::new();
            }
            let root = disc.sqrt();
            let lo = ((-b - root) / (2.0 * a)).max(0.0);
            let hi = ((-b + root) / (2.0 * a)).min(1.0);
            if hi - lo <= 1e-12 {
                return Vec::new();
            }
            let t = |s: f64| span[0] + s * (span[1] - span[0]);
            vec![[t(lo), t(hi)]]
        }
        r::Curve::Circle { frame, radius: rho } => {
            let o = DVec2::new(frame.origin[0], frame.origin[1]);
            let x = DVec2::new(frame.x_axis[0], frame.x_axis[1]);
            let y = DVec2::new(frame.y_axis[0], frame.y_axis[1]);
            let gap = o.distance(centre);
            if gap + rho <= radius {
                return vec![span];
            }
            if gap >= rho + radius || gap + radius <= *rho {
                return Vec::new();
            }
            // Inside over the angles within `half` of the direction to the centre.
            let toward = centre - o;
            let mid = toward.dot(y).atan2(toward.dot(x));
            let cos =
                ((rho * rho + gap * gap - radius * radius) / (2.0 * rho * gap)).clamp(-1.0, 1.0);
            let half = cos.acos();
            let mut out = Vec::new();
            for k in -2..=2 {
                let lo = (mid - half + k as f64 * tau).max(span[0]);
                let hi = (mid + half + k as f64 * tau).min(span[1]);
                if hi - lo > tiny {
                    out.push([lo, hi]);
                }
            }
            out.sort_by(|a, b| a[0].total_cmp(&b[0]));
            out
        }
        _ => {
            const SAMPLES: usize = 256;
            let Some(points) = ocs_solid::geometry::points_on(curve, span, SAMPLES) else {
                return Vec::new();
            };
            let t_of = |k: usize| span[0] + (span[1] - span[0]) * k as f64 / SAMPLES as f64;
            // The parameter between `a` (inside when `a_in`) and `b` where the curve crosses.
            let crossing = |mut a: f64, mut b: f64, a_in: bool| {
                for _ in 0..48 {
                    let m = 0.5 * (a + b);
                    match at(m) {
                        Some(p) if inside(p) == a_in => a = m,
                        _ => b = m,
                    }
                }
                0.5 * (a + b)
            };
            let flags: Vec<bool> = points
                .iter()
                .map(|p| inside(DVec2::new(p[0], p[1])))
                .collect();
            let mut out = Vec::new();
            let mut start = flags[0].then_some(span[0]);
            for k in 1..flags.len() {
                match (flags[k - 1], flags[k]) {
                    (false, true) => start = Some(crossing(t_of(k), t_of(k - 1), true)),
                    (true, false) => {
                        let end = crossing(t_of(k - 1), t_of(k), true);
                        if let Some(s) = start.take() {
                            if end - s > tiny {
                                out.push([s, end]);
                            }
                        }
                    }
                    _ => {}
                }
            }
            if let Some(s) = start {
                if span[1] - s > tiny {
                    out.push([s, span[1]]);
                }
            }
            out
        }
    }
}

/// What a view draws, in paper units around its insertion point.
#[derive(Default)]
pub(crate) struct ViewGeometry {
    pub visible: Vec<EntityType>,
    pub hidden: Vec<EntityType>,
    pub hatch: Option<EntityType>,
    /// The paper extents of the drawn edges.
    pub extents: Option<(DVec2, DVec2)>,
}

fn grow(extents: &mut Option<(DVec2, DVec2)>, p: DVec2) {
    *extents = Some(match *extents {
        Some((lo, hi)) => (lo.min(p), hi.max(p)),
        None => (p, p),
    });
}

fn with_layer(mut entity: EntityType, layer: &str) -> EntityType {
    let common = entity.common_mut();
    common.layer = layer.to_string();
    common.color = Color::ByLayer;
    common.linetype = "ByLayer".to_string();
    common.line_weight = LineWeight::ByLayer;
    entity
}

/// The bodies a section view shows: what lies beyond the cutting plane through `origin` across
/// `sight` (the part in front of the plane along the sight).
fn beyond_plane(breps: &[Brep], origin: DVec3, sight: DVec3) -> Result<Vec<Brep>, String> {
    let mut kept = Vec::new();
    for brep in breps {
        match ocs_solid::model::slice(brep, origin.to_array(), sight.to_array()) {
            Ok(Some((_behind, front))) => kept.push(front),
            Ok(None) => {
                // The plane misses the body: it lies wholly on the side of its centroid.
                let centre = ocs_solid::model::mass_properties(brep)
                    .map(|mass| DVec3::from_array(mass.centroid))
                    .map_err(|e| format!("{e:?}"))?;
                if (centre - origin).dot(sight) > 0.0 {
                    kept.push(brep.clone());
                }
            }
            Err(error) => {
                return Err(
                    crate::tf!("could not cut a solid: {}", format!("{error:?}")).into_owned(),
                )
            }
        }
    }
    Ok(kept)
}

/// The geometry of a view of `breps` as `spec` defines it (a section is cut first).
/// Once `cancel` says so the work stops, with an error.
pub(crate) fn view_geometry(
    breps: &[Brep],
    spec: &ViewSpec,
    cancel: &(dyn Fn() -> bool + Sync),
) -> Result<ViewGeometry, String> {
    let frame = spec.frame;
    let section = spec.kind == ViewKind::Section;
    let shown: Vec<Brep> = if section {
        beyond_plane(breps, spec.cut_origin, frame.d)?
    } else {
        breps.to_vec()
    };
    let mut geometry = ViewGeometry::default();
    // A detail keeps what lies inside its circle (on paper, around its insertion point).
    let window = (spec.kind == ViewKind::Detail).then(|| detail_circle(spec));
    if !shown.is_empty() {
        let projection = ocs_solid::model::projected_view_cancellable(
            &shown,
            frame.x.to_array(),
            frame.y.to_array(),
            frame.d.to_array(),
            cancel,
        )?;
        let shift = DVec2::new(spec.anchor.dot(frame.x), spec.anchor.dot(frame.y));
        let add = |curves: &[(r::Curve, [f64; 2])],
                   layer: &str,
                   out: &mut Vec<EntityType>,
                   extents: &mut Option<(DVec2, DVec2)>| {
            for (curve, span) in merged_arcs(curves) {
                let span = &span;
                let Some(curve) = screen_curve(&curve, shift, spec.scale) else {
                    continue;
                };
                let pieces = match window {
                    Some((centre, radius)) => inside_circle(&curve, *span, centre, radius),
                    None => vec![*span],
                };
                for span in &pieces {
                    if let Some(samples) = ocs_solid::geometry::points_on(&curve, *span, 8) {
                        for p in samples {
                            grow(extents, DVec2::new(p[0], p[1]));
                        }
                    }
                    if let Some(entity) =
                        super::solid_edit_ops::curve_entity(&curve, *span, DVec3::ZERO)
                    {
                        out.push(with_layer(entity, layer));
                    }
                }
            }
        };
        add(
            &projection.visible,
            LAYER_VISIBLE,
            &mut geometry.visible,
            &mut geometry.extents,
        );
        if spec.hidden {
            let mut ignore = None;
            add(
                &projection.hidden,
                LAYER_HIDDEN,
                &mut geometry.hidden,
                &mut ignore,
            );
        }
    }
    if section {
        geometry.hatch = section_hatch(breps, spec)?;
    }
    Ok(geometry)
}

/// The hatch of a section's cut faces: the plane section of the uncut solids, on paper.
fn section_hatch(breps: &[Brep], spec: &ViewSpec) -> Result<Option<EntityType>, String> {
    let mut runs = Vec::new();
    let mut size = 0.0f64;
    for brep in breps {
        let curves = match ocs_solid::model::plane_section(
            brep,
            spec.cut_origin.to_array(),
            spec.frame.d.to_array(),
        ) {
            Ok(curves) => curves,
            Err(_) => continue,
        };
        for (curve, span) in curves {
            let Some(paper) = paper_curve(&curve, &spec.frame, spec.anchor, spec.scale) else {
                // A curve that does not lie in the cutting plane cannot bound the cut face.
                continue;
            };
            if let Some(run) = curve_run(&paper, span) {
                for p in &run.points {
                    size = size.max(p.abs().max_element());
                }
                runs.push(run);
            }
        }
    }
    if runs.is_empty() {
        return Ok(None);
    }
    let loops = chain_loops(runs, 1e-6 * size.max(1.0));
    if loops.is_empty() {
        return Ok(None);
    }
    let mut hatch = document::entities::Hatch::new();
    for ring in loops {
        let mut edge = document::entities::PolylineEdge::new(Vec::new(), true);
        for (point, bulge) in ring
            .points
            .iter()
            .zip(ring.bulges.iter().chain(std::iter::repeat(&0.0)))
        {
            edge.add_vertex(Vector2::new(point.x, point.y), *bulge);
        }
        let mut flags = document::entities::BoundaryPathFlags::new();
        flags.set_polyline(true);
        flags.set_external(true);
        let mut path = document::entities::BoundaryPath::with_flags(flags);
        path.add_edge(document::entities::BoundaryEdge::Polyline(edge));
        hatch.add_path(path);
    }
    hatch.normal = Vector3::new(0.0, 0.0, 1.0);
    hatch.pattern = document::entities::HatchPattern::new("ANSI31");
    hatch.is_solid = false;
    hatch.is_associative = false;
    hatch.pattern_type = document::entities::HatchPatternType::Predefined;
    hatch.pattern_angle = 0.0;
    hatch.pattern_scale = 1.0;
    crate::entities::hatch::normalize_scripted_hatch(&mut hatch)?;
    // About 3 paper units between hatch lines, whatever unit the pattern file is in.
    let spacing = hatch
        .pattern
        .lines
        .first()
        .map(|line| (line.offset.x.powi(2) + line.offset.y.powi(2)).sqrt())
        .unwrap_or(0.0);
    if spacing > 1e-12 {
        hatch.pattern_scale = 3.0 / spacing;
        hatch.pattern = document::entities::HatchPattern::new("ANSI31");
        crate::entities::hatch::normalize_scripted_hatch(&mut hatch)?;
    }
    Ok(Some(with_layer(
        EntityType::Hatch(Box::new(hatch)),
        LAYER_HATCH,
    )))
}

fn text(value: &str, at: DVec2, height: f64) -> EntityType {
    let mut text = document::entities::Text::new();
    text.value = value.to_string();
    text.height = height;
    text.insertion_point = Vector3::new(at.x, at.y, 0.0);
    text.alignment_point = Some(Vector3::new(at.x, at.y, 0.0));
    text.horizontal_alignment = document::entities::TextHorizontalAlignment::Center;
    text.vertical_alignment = document::entities::TextVerticalAlignment::Top;
    text.style = "Standard".to_string();
    with_layer(EntityType::Text(Box::new(text)), LAYER_ANNOTATION)
}

/// The label under a section view: "SECTION A-A" and its scale.
fn section_label(spec: &ViewSpec, extents: Option<(DVec2, DVec2)>) -> Vec<EntityType> {
    let (lo, hi) = extents.unwrap_or((DVec2::ZERO, DVec2::ZERO));
    let x = (lo.x + hi.x) * 0.5;
    let top = lo.y - 6.0;
    vec![
        text(
            &crate::tf!("SECTION {}-{}", spec.label, spec.label),
            DVec2::new(x, top),
            LABEL_HEIGHT,
        ),
        text(
            &crate::tf!("SCALE {}", scale_text(spec.ratio()).replace(':', " : ")),
            DVec2::new(x, top - LABEL_HEIGHT - 2.0),
            SCALE_HEIGHT,
        ),
    ]
}

/// The label under a detail view: "DETAIL B" and its scale.
fn detail_label(spec: &ViewSpec) -> Vec<EntityType> {
    let (centre, radius) = detail_circle(spec);
    let top = centre.y - radius - 6.0;
    vec![
        text(
            &crate::tf!("DETAIL {}", spec.label),
            DVec2::new(centre.x, top),
            LABEL_HEIGHT,
        ),
        text(
            &crate::tf!("SCALE {}", scale_text(spec.ratio()).replace(':', " : ")),
            DVec2::new(centre.x, top - LABEL_HEIGHT - 2.0),
            SCALE_HEIGHT,
        ),
    ]
}

fn circle(centre: DVec2, radius: f64, layer: &str) -> EntityType {
    let mut circle = document::entities::Circle::new();
    circle.center = Vector3::new(centre.x, centre.y, 0.0);
    circle.radius = radius;
    with_layer(EntityType::Circle(circle), layer)
}

/// The mark of a detail on its parent view, in the parent's paper units around the parent's
/// insertion point: the circle round the part shown enlarged and the detail's letter outside
/// it, up and to the right.
fn detail_mark(parent: &ViewSpec, detail: &ViewSpec) -> Vec<EntityType> {
    let centre = parent
        .frame
        .paper(detail.cut_ends[0], parent.anchor, parent.scale);
    let radius = detail.cut_ends[0].distance(detail.cut_ends[1]) * parent.scale;
    if radius <= 0.0 || !radius.is_finite() {
        return Vec::new();
    }
    let corner = DVec2::splat(std::f64::consts::FRAC_1_SQRT_2);
    let letter = centre
        + corner * (radius + 1.5 + LETTER_HEIGHT * 0.5)
        + DVec2::new(0.0, LETTER_HEIGHT * 0.5);
    vec![
        circle(centre, radius, LAYER_ANNOTATION),
        text(&detail.label, letter, LETTER_HEIGHT),
    ]
}

fn lwpolyline(points: &[DVec2], width: (f64, f64), layer: &str) -> EntityType {
    let mut pline = document::entities::LwPolyline::new();
    for (k, p) in points.iter().enumerate() {
        let mut vertex = document::entities::LwVertex::new(Vector2::new(p.x, p.y));
        if k + 1 < points.len() {
            vertex.start_width = width.0;
            vertex.end_width = width.1;
        }
        pline.add_vertex(vertex);
    }
    with_layer(EntityType::LwPolyline(pline), layer)
}

/// The cutting-plane line of a section on its parent view, in the parent's paper units around
/// the parent's insertion point: a thin chain line, thick ends, arrows pointing the way the
/// section looks and the section's letter at each arrow.
fn cut_line(parent: &ViewSpec, section: &ViewSpec) -> Vec<EntityType> {
    let a = parent
        .frame
        .paper(section.cut_ends[0], parent.anchor, parent.scale);
    let b = parent
        .frame
        .paper(section.cut_ends[1], parent.anchor, parent.scale);
    let Some(along) = (b - a).try_normalize() else {
        return Vec::new();
    };
    let look = DVec2::new(
        section.frame.d.dot(parent.frame.x),
        section.frame.d.dot(parent.frame.y),
    );
    let look = look
        .try_normalize()
        .unwrap_or(DVec2::new(-along.y, along.x));
    let mut out = Vec::new();
    let mut line = document::entities::Line::from_points(
        Vector3::new(a.x, a.y, 0.0),
        Vector3::new(b.x, b.y, 0.0),
    );
    line.common.layer = LAYER_ANNOTATION.to_string();
    line.common.linetype = CUT_LINETYPE.to_string();
    out.push(EntityType::Line(line));
    let thick = 6.0f64.min((b - a).length() * 0.25);
    for (end, inward) in [(a, along), (b, -along)] {
        out.push(lwpolyline(
            &[end, end + inward * thick],
            (0.7, 0.7),
            LAYER_ANNOTATION,
        ));
        // The arrow leaves the line the way the section looks.
        let tip = end + look * 9.0;
        out.push(lwpolyline(
            &[end, end + look * 6.0],
            (0.25, 0.25),
            LAYER_ANNOTATION,
        ));
        out.push(lwpolyline(
            &[end + look * 6.0, tip],
            (2.0, 0.0),
            LAYER_ANNOTATION,
        ));
        let letter =
            tip + look * (LETTER_HEIGHT * 0.5 + 1.5) + DVec2::new(0.0, LETTER_HEIGHT * 0.5);
        let mut t = text(&section.label, letter, LETTER_HEIGHT);
        if let EntityType::Text(text) = &mut t {
            text.vertical_alignment = document::entities::TextVerticalAlignment::Top;
        }
        out.push(t);
    }
    out
}

/// A fingerprint of `breps`: equal for the same model, different once it changes.
pub(crate) fn fingerprint(breps: &[(Handle, Brep)]) -> u64 {
    struct Writer(std::collections::hash_map::DefaultHasher);
    impl std::fmt::Write for Writer {
        fn write_str(&mut self, s: &str) -> std::fmt::Result {
            self.0.write(s.as_bytes());
            Ok(())
        }
    }
    let mut writer = Writer(std::collections::hash_map::DefaultHasher::new());
    for (handle, brep) in breps {
        // The solid as the drawing file stores it (ACIS), so a body read back from a saved
        // file prints the same as the one it was saved from.
        // Written, read back and written again: reading normalises how curves are
        // parameterised, so the text no longer depends on how the body was made.
        let normal = crate::scene::convert::acis_export::solid_to_sat(brep).and_then(|sat| {
            let (mut bodies, loss) = ocs_solid::lift(&sat);
            if !loss.is_empty() || bodies.len() != 1 {
                return None;
            }
            crate::scene::convert::acis_export::solid_to_sat(&bodies.pop()?.brep)
        });
        match normal {
            Some(sat) => {
                let _ = write!(writer, "{}:{};", handle.value(), sat.to_sat_string());
            }
            None => {
                let _ = write!(writer, "{}:{:?};", handle.value(), brep);
            }
        }
    }
    writer.0.finish()
}

/// The paper rectangle a view of `corners` (model points) takes in `frame` at `scale`, around
/// its insertion point.
pub(crate) fn paper_box(
    corners: &[DVec3],
    frame: &Frame,
    anchor: DVec3,
    scale: f64,
) -> (DVec2, DVec2) {
    let mut extents = None;
    for c in corners {
        grow(&mut extents, frame.paper(*c, anchor, scale));
    }
    extents.unwrap_or((DVec2::ZERO, DVec2::ZERO))
}

// ---------------------------------------------------------------------------------------------
// The drawing
// ---------------------------------------------------------------------------------------------

/// A drawing view found on a layout.
#[derive(Clone, Debug)]
pub(crate) struct PlacedView {
    pub handle: Handle,
    pub block: String,
    pub at: DVec2,
    /// The layout block the view is drawn on (the tests check it).
    #[cfg_attr(not(test), allow(dead_code))]
    pub owner: Handle,
    pub spec: ViewSpec,
}

/// How the points a dimension measures relate to the drawing views on the sheet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum ViewMeasure {
    /// No measured point lies on a drawing view: the dimension measures the sheet.
    Sheet,
    /// The measured points lie on drawing views of this scale (paper units per model unit).
    Scale(f64),
    /// A measured point lies on an isometric view, where lengths are not true lengths.
    Isometric,
    /// The measured points lie on drawing views of different scales.
    Mixed,
}

/// Whether a view shows the model's lengths true to its scale: an orthographic view along
/// one of the model's axes, or a section (its cut faces lie in the drawing plane).
pub(crate) fn shows_true_lengths(spec: &ViewSpec) -> bool {
    // An IFC view is upright or from above: the drawing plane holds true lengths.
    if spec.kind == ViewKind::Section || spec.ifc.is_some() {
        return true;
    }
    let d = spec.frame.d.abs();
    [d.x, d.y, d.z].iter().filter(|c| **c > 1.0 - 1e-9).count() == 1
}

/// What the interactive commands need to know of the drawing when they start.
#[derive(Clone, Debug, Default)]
pub(crate) struct ModelInfo {
    /// The solids of model space with the corners of the box each one takes.
    pub solids: Vec<(Handle, DVec3, DVec3)>,
    pub views: Vec<PlacedView>,
    pub room: DVec2,
}

impl ModelInfo {
    /// The box round the solids `only` names (all of them when it is empty).
    fn extent(&self, only: &[Handle]) -> Option<(DVec3, DVec3)> {
        self.solids
            .iter()
            .filter(|(handle, ..)| only.is_empty() || only.contains(handle))
            .map(|(_, lo, hi)| (*lo, *hi))
            .reduce(|(lo, hi), (a, b)| (lo.min(a), hi.max(b)))
    }

    /// The corners of that box.
    fn corners(&self, only: &[Handle]) -> Vec<DVec3> {
        let Some((lo, hi)) = self.extent(only) else {
            return Vec::new();
        };
        (0..8)
            .map(|k| {
                DVec3::new(
                    if k & 1 == 0 { lo.x } else { hi.x },
                    if k & 2 == 0 { lo.y } else { hi.y },
                    if k & 4 == 0 { lo.z } else { hi.z },
                )
            })
            .collect()
    }

    /// [`Self::corners`] of what `spec` shows.
    fn corners_of(&self, spec: &ViewSpec) -> Vec<DVec3> {
        match spec.ifc {
            Some(_) => spec.corners(),
            None => self.corners(&spec.sources),
        }
    }

    /// The middle of that box: the model point at a base view's insertion point.
    fn anchor(&self, only: &[Handle]) -> DVec3 {
        self.extent(only)
            .map_or(DVec3::ZERO, |(lo, hi)| (lo + hi) * 0.5)
    }
}

/// The 3D solids inside the block `insert` refers to, placed by `outer` and the reference,
/// nested references followed up to 16 deep.
fn block_solids(
    doc: &document::Document,
    insert: &document::entities::Insert,
    outer: glam::DMat4,
    depth: usize,
    out: &mut Vec<Brep>,
) {
    if depth > 16 {
        return;
    }
    let matrix = outer * crate::entities::block_ref::insert_matrix(doc, insert);
    for member in doc.entities_in_block(&insert.block_name) {
        match member {
            EntityType::Solid3D(solid) => {
                let Some(brep) = crate::scene::convert::solid3d_tess::solid_record(solid) else {
                    continue;
                };
                let c = |k: usize| matrix.col(k).truncate().to_array();
                let placed = ocs_solid::model::transform(
                    &brep,
                    &ocs_solid::model::affine(c(0), c(1), c(2), c(3)),
                );
                if let Ok(placed) = placed {
                    out.push(placed);
                }
            }
            EntityType::Insert(inner) => block_solids(doc, inner, matrix, depth + 1, out),
            _ => {}
        }
    }
}

/// What a view's block holds and the fingerprint of the model it was drawn from.
type Contents = Result<(Vec<EntityType>, u64), String>;

/// What a view is drawn from: copies, so that it can be drawn on any thread.
enum ViewModel {
    Solids(Vec<(Handle, Brep)>),
    Ifc(IfcFile),
}

impl ViewModel {
    /// Equal for the same model, different once it changes.
    fn fingerprint(&self) -> Result<u64, String> {
        match self {
            ViewModel::Solids(solids) => Ok(fingerprint(solids)),
            ViewModel::Ifc(file) => file.fingerprint(),
        }
    }

    /// Whether this is what `spec` is drawn from; `sources` are the solids it was made for.
    fn is_of(&self, sources: &[Handle], spec: &ViewSpec) -> bool {
        match (self, &spec.ifc) {
            (ViewModel::Solids(_), None) => sources == spec.sources,
            (ViewModel::Ifc(file), Some(source)) => file.is(source),
            _ => false,
        }
    }
}

/// The block contents of the view `spec` (not a marking) of `model`. It reads nothing of the
/// application, so it can run on any thread; once `cancel` says so it stops, with an error.
fn draw_view(
    model: &ViewModel,
    spec: &ViewSpec,
    cancel: &(dyn Fn() -> bool + Sync),
) -> Contents {
    let contents = draw_contents(model, spec, cancel)?;
    Ok((contents, model.fingerprint()?))
}

fn draw_contents(
    model: &ViewModel,
    spec: &ViewSpec,
    cancel: &(dyn Fn() -> bool + Sync),
) -> Result<Vec<EntityType>, String> {
    let (mut contents, extents) = match (model, &spec.ifc) {
        (ViewModel::Ifc(file), Some(source)) => {
            let (lines, extents) = file.draw(source, spec, cancel)?;
            if lines.is_empty() {
                return Err(crate::t!("nothing of the model is seen in this view").into_owned());
            }
            (lines, extents)
        }
        (ViewModel::Solids(solids), None) if !solids.is_empty() => {
            let breps: Vec<Brep> = solids.iter().map(|(_, b)| b.clone()).collect();
            let geometry = view_geometry(&breps, spec, cancel)?;
            let mut contents = Vec::new();
            contents.extend(geometry.hatch);
            contents.extend(geometry.hidden);
            contents.extend(geometry.visible);
            (contents, geometry.extents)
        }
        _ => return Err(crate::t!("the model has no 3D solids to show").into_owned()),
    };
    if spec.kind == ViewKind::Section {
        contents.extend(section_label(spec, extents));
    }
    if spec.kind == ViewKind::Detail {
        if contents.is_empty() {
            return Err(
                crate::t!("nothing of the model lies inside the detail circle").into_owned(),
            );
        }
        let (centre, radius) = detail_circle(spec);
        contents.push(circle(centre, radius, LAYER_ANNOTATION));
        contents.extend(detail_label(spec));
    }
    if contents.is_empty() {
        return Err(crate::t!("nothing of the model is seen in this view").into_owned());
    }
    Ok(contents)
}

/// A view worked out before it is placed.
#[derive(Clone, Debug)]
struct Drawn {
    spec: ViewSpec,
    contents: Contents,
}

/// A placed view drawn again, as it was defined when the update started.
#[derive(Clone, Debug)]
struct UpdatedView {
    handle: Handle,
    spec: ViewSpec,
    contents: Contents,
}

/// An update of the views of a drawing: copies of what they are drawn from.
struct ViewsUpdate {
    /// The models of the views, once for all the views that show the same one, with the
    /// solids each was limited to.
    models: Vec<(Vec<Handle>, ViewModel)>,
    /// The views that show a model, each with its place in `models`.
    views: Vec<(Handle, ViewSpec, usize)>,
    /// Draw every view, not only those whose model changed.
    all: bool,
}

impl ViewsUpdate {
    /// The views drawn again. Once `cancel` says so the rest is left out.
    fn run(self, cancel: &(dyn Fn() -> bool + Sync)) -> Vec<UpdatedView> {
        let mut out = Vec::new();
        for (group, (_, model)) in self.models.iter().enumerate() {
            if cancel() {
                break;
            }
            let print = model.fingerprint();
            for (handle, spec, _) in self.views.iter().filter(|(.., of)| *of == group) {
                if cancel() {
                    break;
                }
                if self.all || print != Ok(spec.fingerprint) {
                    let contents = print.clone().and_then(|print| {
                        draw_contents(model, spec, cancel).map(|contents| (contents, print))
                    });
                    out.push(UpdatedView {
                        handle: *handle,
                        spec: spec.clone(),
                        contents,
                    });
                }
            }
        }
        out
    }
}

/// A request an interactive command hands to the application when its input is complete.
#[derive(Clone, Debug)]
enum Request {
    /// The views VIEWUPDATE has drawn again.
    Update {
        views: Result<Vec<UpdatedView>, String>,
    },
    /// The solids picked for a base view, and the layout VIEWBASE was started on.
    Solids {
        picked: Vec<Handle>,
        layout: Option<String>,
    },
    Base {
        spec: ViewSpec,
        at: DVec2,
    },
    Projected {
        parent: Handle,
        toward: (i32, i32),
        at: DVec2,
    },
    Section {
        parent: Handle,
        a: DVec2,
        b: DVec2,
        at: DVec2,
    },
    Detail {
        parent: Handle,
        /// The circle on the parent's paper.
        centre: DVec2,
        radius: f64,
        scale: f64,
        at: DVec2,
    },
}

thread_local! {
    /// The request handed from a command to the application. Per thread: the commands and
    /// their dispatch run on the one UI thread, and tests running side by side keep their own.
    static PENDING: std::cell::RefCell<Option<(Request, Option<Drawn>)>> = const { std::cell::RefCell::new(None) };
}
const RUN: &str = "_OCSDRAWVIEWRUN";

fn hand_over(request: Request) -> CmdResult {
    hand_over_drawn(request, None)
}

/// [`hand_over`] with the view the request places, when it is worked out already.
fn hand_over_drawn(request: Request, drawn: Option<Drawn>) -> CmdResult {
    PENDING.with(|pending| *pending.borrow_mut() = Some((request, drawn)));
    CmdResult::Dispatch(RUN.to_string())
}

impl OpenCADStudio {
    /// The 3D solids of model space with their bodies, `only` limiting them when not empty:
    /// solids drawn in model space and solids inside the blocks inserted there (nested
    /// blocks too), each placed where its block reference puts it. The handle is that of
    /// the model-space solid or block reference.
    fn model_solids(&self, i: usize, only: &[Handle]) -> Vec<(Handle, Brep)> {
        let scene = &self.tabs[i].scene;
        let doc = &scene.session.document;
        let model = scene.model_space_block_handle();
        let mut out = Vec::new();
        for entity in doc.entities() {
            let handle = entity.common().handle;
            if entity.common().owner_handle != model
                || (!only.is_empty() && !only.contains(&handle))
            {
                continue;
            }
            match entity {
                EntityType::Solid3D(solid) => {
                    let brep = scene
                        .models
                        .solid_models
                        .get(&handle)
                        .cloned()
                        .or_else(|| crate::scene::convert::solid3d_tess::solid_record(solid));
                    if let Some(brep) = brep {
                        out.push((handle, brep));
                    }
                }
                EntityType::Insert(insert) => {
                    let mut bodies = Vec::new();
                    block_solids(doc, insert, glam::DMat4::IDENTITY, 0, &mut bodies);
                    out.extend(bodies.into_iter().map(|b| (handle, b)));
                }
                _ => {}
            }
        }
        out
    }

    /// Every drawing view on every layout.
    fn placed_views(&self, i: usize) -> Vec<PlacedView> {
        let scene = &self.tabs[i].scene;
        scene
            .session
            .document
            .entities()
            .filter_map(|entity| {
                let EntityType::Insert(insert) = entity else {
                    return None;
                };
                let record = insert.common.extended_data.get_record(APP)?;
                let spec = ViewSpec::from_xdata(record)?;
                Some(PlacedView {
                    handle: insert.common.handle,
                    block: insert.block_name.clone(),
                    at: DVec2::new(insert.insert_point.x, insert.insert_point.y),
                    owner: insert.common.owner_handle,
                    spec,
                })
            })
            .collect()
    }

    /// The drawing view a block reference (or a block reference on the way to it) is; a
    /// section's cutting line and a detail's mark are not views.
    fn drawing_view_of(
        &self,
        i: usize,
        handles: impl IntoIterator<Item = Handle>,
    ) -> Option<ViewSpec> {
        let doc = &self.tabs[i].scene.session.document;
        handles.into_iter().find_map(|handle| {
            let EntityType::Insert(insert) = doc.get_entity(handle)? else {
                return None;
            };
            let spec = ViewSpec::from_xdata(insert.common.extended_data.get_record(APP)?)?;
            (!spec.kind.is_marking()).then_some(spec)
        })
    }

    /// How the points a dimension has acquired so far lie on the drawing views. A point is
    /// on a view when it snapped to the view's geometry; free points and other sheet
    /// geometry go with any view, as sheet points go with a viewport.
    pub(crate) fn drawing_view_measure(&self, i: usize) -> ViewMeasure {
        let mut scale: Option<f64> = None;
        for snap in self
            .accepted_snaps()
            .iter()
            .filter(|snap| snap.viewport.is_none())
        {
            let mut source = snap.source.as_ref();
            while let Some(found) = source {
                let path =
                    std::iter::once(found.source.handle).chain(found.block_path.iter().copied());
                if let Some(spec) = self.drawing_view_of(i, path) {
                    if !shows_true_lengths(&spec) {
                        return ViewMeasure::Isometric;
                    }
                    match scale {
                        Some(previous) if ((previous - spec.scale) / previous).abs() > 1e-9 => {
                            return ViewMeasure::Mixed;
                        }
                        _ => scale = Some(spec.scale),
                    }
                }
                source = found.intersection.as_deref();
            }
        }
        scale.map_or(ViewMeasure::Sheet, ViewMeasure::Scale)
    }

    fn model_info(&self, i: usize) -> Option<ModelInfo> {
        let solids = self.model_solids(i, &[]);
        let solids: Vec<(Handle, DVec3, DVec3)> = solids
            .iter()
            .filter_map(|(handle, brep)| {
                let (lo, hi) = ocs_solid::model::bounds(brep).ok()?;
                let (lo, hi) = (DVec3::from_array(lo), DVec3::from_array(hi));
                (lo.is_finite() && hi.is_finite()).then_some((*handle, lo, hi))
            })
            .collect();
        let views = self.placed_views(i);
        if solids.is_empty() && !views.iter().any(|v| v.spec.ifc.is_some()) {
            return None;
        }
        let ((x0, y0), (x1, y1)) = self.tabs[i].scene.mview_paper_bounds();
        Some(ModelInfo {
            solids,
            views,
            room: DVec2::new((x1 - x0).abs(), (y1 - y0).abs()),
        })
    }

    /// The layers and linetypes the views draw with, added when missing.
    fn ensure_view_styles(&mut self, i: usize) {
        let doc = &mut self.tabs[i].scene.session.document;
        let linetype = |doc: &mut document::Document, name: &str, pattern: &[f64]| {
            if doc.line_types.contains(name) {
                return;
            }
            let mut lt = document::tables::LineType::new(name);
            lt.handle = doc.allocate_handle();
            for &length in pattern {
                lt.add_element(if length >= 0.0 {
                    document::tables::LineTypeElement::dash(length)
                } else {
                    document::tables::LineTypeElement::space(-length)
                });
            }
            lt.pattern_length = pattern.iter().map(|l| l.abs()).sum();
            let _ = doc.line_types.add(lt);
        };
        // The usual ISO HIDDEN2 and CENTER2 patterns.
        linetype(doc, HIDDEN_LINETYPE, &[3.175, -1.5875]);
        linetype(doc, CUT_LINETYPE, &[9.525, -1.5875, 1.5875, -1.5875]);
        for (name, color, ltype, weight) in [
            (LAYER_VISIBLE, 7, "Continuous", 50),
            (LAYER_HIDDEN, 7, HIDDEN_LINETYPE, 25),
            (LAYER_HATCH, 8, "Continuous", 13),
            (LAYER_ANNOTATION, 7, "Continuous", 25),
        ] {
            if !doc.layers.contains(name) {
                let mut layer = document::tables::Layer::new(name);
                layer.handle = doc.allocate_handle();
                layer.color = Color::from_index(color);
                layer.line_type = ltype.to_string();
                layer.line_weight = LineWeight::Value(weight);
                let _ = doc.layers.add(layer);
            }
        }
    }

    fn next_view_id(&self, i: usize) -> u32 {
        self.placed_views(i)
            .iter()
            .map(|v| v.spec.id.max(v.spec.section))
            .max()
            .unwrap_or(0)
            + 1
    }

    fn unused_block_name(&self, i: usize, stem: &str) -> String {
        let doc = &self.tabs[i].scene.session.document;
        (1..)
            .map(|n| format!("{stem}{n}"))
            .find(|name| doc.block_records.get(name).is_none())
            .unwrap()
    }

    /// The block contents of `spec` drawn from the current model.
    fn view_contents(&self, i: usize, spec: &ViewSpec, all_views: &[PlacedView]) -> Contents {
        if let Some(marked) = spec.kind.marked() {
            let owner = all_views
                .iter()
                .find(|v| v.spec.kind == marked && v.spec.id == spec.section)
                .ok_or_else(|| match marked {
                    ViewKind::Detail => crate::t!("its detail view is gone").into_owned(),
                    _ => crate::t!("its section view is gone").into_owned(),
                })?;
            let parent = all_views
                .iter()
                .find(|v| v.spec.id == spec.parent && !v.spec.kind.is_marking())
                .ok_or_else(|| crate::t!("its parent view is gone").into_owned())?;
            let marking = match marked {
                ViewKind::Detail => detail_mark(&parent.spec, &owner.spec),
                _ => cut_line(&parent.spec, &owner.spec),
            };
            return Ok((marking, 0));
        }
        draw_view(&self.view_model(i, spec), spec, &|| false)
    }

    /// What `spec` is drawn from. An IFC file is not read here.
    fn view_model(&self, i: usize, spec: &ViewSpec) -> ViewModel {
        match &spec.ifc {
            Some(source) => {
                let host = self.tabs[i].current_path.as_deref();
                let base = host.and_then(std::path::Path::parent);
                ViewModel::Ifc(IfcFile::new(&source.path, base.unwrap_or(std::path::Path::new("."))))
            }
            None => ViewModel::Solids(self.model_solids(i, &spec.sources)),
        }
    }

    /// Put a new view, drawn as `contents`, on the current layout at paper point `at`; its
    /// handle.
    fn place_view(
        &mut self,
        i: usize,
        mut spec: ViewSpec,
        at: DVec2,
        contents: Contents,
    ) -> Result<Handle, String> {
        let (mut contents, print) = contents?;
        spec.fingerprint = print;
        let mut layer = "0".to_string();
        if let Some(source) = &spec.ifc {
            let doc = &mut self.tabs[i].scene.session.document;
            if source.layers == crate::ifc_plan::layers::LayerMode::Current {
                // Its lines take the layer of the reference.
                layer.clone_from(&doc.header.current_layer_name);
            }
            contents = ifc::set_layers(doc, source, contents)?;
        }
        let stem = match spec.kind {
            ViewKind::Cut => "_OCSCUT",
            ViewKind::Mark => "_OCSMARK",
            _ => "_OCSVIEW",
        };
        let name = self.unused_block_name(i, stem);
        let scene = &mut self.tabs[i].scene;
        scene.redefine_block_raw(&name, Vector3::ZERO, contents)?;
        let mut insert = document::entities::Insert::new(name, Vector3::new(at.x, at.y, 0.0));
        insert.common.layer = layer;
        insert.common.owner_handle = scene.current_layout_block_handle_pub();
        insert.common.extended_data.add_record(spec.to_xdata());
        let handle = scene.add_entity(EntityType::Insert(Box::new(insert)));
        if handle.is_null() {
            return Err(crate::t!("the view could not be added to the layout").into_owned());
        }
        Ok(handle)
    }

    /// Put a marking (a cutting line or a detail's circle) on its parent view at `at`.
    fn place_marking(&mut self, i: usize, spec: ViewSpec, at: DVec2) -> Result<Handle, String> {
        let contents = self.view_contents(i, &spec, &self.placed_views(i));
        self.place_view(i, spec, at, contents)
    }

    /// Replace what `view` shows by `contents`. A cutting line also moves with its parent view.
    fn regenerate_view(
        &mut self,
        i: usize,
        view: &PlacedView,
        all_views: &[PlacedView],
        contents: Contents,
    ) -> Result<(), String> {
        let (mut contents, print) = contents?;
        if let Some(source) = view.spec.ifc.as_ref().filter(|_| !view.spec.kind.is_marking()) {
            let doc = &mut self.tabs[i].scene.session.document;
            contents = ifc::set_layers(doc, source, contents)?;
            ifc::keep_handles(doc, &view.block, &mut contents);
        }
        let parent_at = all_views
            .iter()
            .find(|v| v.spec.id == view.spec.parent && !v.spec.kind.is_marking())
            .map(|v| v.at);
        let scene = &mut self.tabs[i].scene;
        scene.redraw_block_raw(&view.block, contents)?;
        let Some(EntityType::Insert(mut insert)) =
            scene.session.document.get_entity(view.handle).cloned()
        else {
            return Ok(());
        };
        if view.spec.kind.is_marking() {
            if let Some(at) = parent_at {
                insert.insert_point = Vector3::new(at.x, at.y, insert.insert_point.z);
            }
        } else {
            let mut spec = view.spec.clone();
            spec.fingerprint = print;
            insert.common.extended_data.remove_record(APP);
            insert.common.extended_data.add_record(spec.to_xdata());
        }
        scene.update_entity(EntityType::Insert(insert));
        Ok(())
    }

    pub(in crate::app) fn in_paper_space(&self, i: usize) -> bool {
        let session = &self.tabs[i].scene.session;
        !session.current_layout.eq_ignore_ascii_case("Model") && session.active_viewport.is_none()
    }

    fn first_angle_default(&self, i: usize) -> bool {
        crate::entities::drawing_vars::drawing_variable(
            &self.tabs[i].scene.session.document,
            PROJECTION_VARIABLE,
        )
        .map_or(true, |value| !value.trim().eq_ignore_ascii_case("THIRD"))
    }

    fn run_view_request(&mut self, i: usize) -> Task<Message> {
        let Some((request, drawn)) = PENDING.with(|pending| pending.borrow_mut().take()) else {
            return Task::none();
        };
        match request {
            Request::Solids { picked, layout } => {
                self.tabs[i].scene.session.deselect_all();
                let switched = layout.map_or_else(Task::none, |name| self.on_layout_switch(name));
                Task::batch([switched, self.start_base_view(i, &picked)])
            }
            Request::Update { views } => {
                let result = views.and_then(|views| self.apply_views_update(i, views, true));
                self.report_views_update(result);
                Task::none()
            }
            Request::Base { spec, at } => {
                let label = if spec.ifc.is_some() { "IFC2PLAN" } else { "VIEWBASE" };
                let again = spec.clone();
                let contents = match self
                    .drawn_or_waiting(i, label, &spec, drawn, || Request::Base { spec: again, at })
                {
                    Ok(contents) => contents,
                    Err(waiting) => return waiting,
                };
                self.push_undo_snapshot(i, label);
                self.ensure_view_styles(i);
                let mut spec = spec;
                spec.id = self.next_view_id(i);
                let projection = if spec.first_angle { "FIRST" } else { "THIRD" };
                crate::entities::drawing_vars::set_drawing_variable(
                    &mut self.tabs[i].scene.session.document,
                    PROJECTION_VARIABLE,
                    projection,
                );
                match self.place_view(i, spec.clone(), at, contents) {
                    Ok(handle) => {
                        self.finish_view_edit(i);
                        if spec.kind == ViewKind::Section {
                            self.command_line.push_output(&crate::tf!(
                                "VIEWSECTION: section {}-{} placed (scale {}).",
                                spec.label,
                                spec.label,
                                scale_text(spec.ratio())
                            ));
                            return Task::none();
                        }
                        self.command_line.push_output(&crate::tf!(
                            "VIEWBASE: base view placed ({}, scale {}).",
                            spec.frame_name(),
                            scale_text(spec.ratio())
                        ));
                        self.start_viewproj(i, Some(handle))
                    }
                    Err(error) => {
                        self.command_line
                            .push_error(&crate::tf!("VIEWBASE: {}.", error));
                        Task::none()
                    }
                }
            }
            Request::Projected { parent, toward, at } => {
                let views = self.placed_views(i);
                let Some(parent_view) = views.iter().find(|v| v.handle == parent).cloned() else {
                    self.command_line
                        .push_error(&crate::t!("VIEWPROJ: the parent view is gone."));
                    return Task::none();
                };
                let Some(spec) = projected_spec(&parent_view.spec, toward) else {
                    self.command_line
                        .push_error(&crate::t!("VIEWPROJ: no view can be projected that way."));
                    return self.start_viewproj(i, Some(parent));
                };
                let contents = match self.drawn_or_waiting(i, "VIEWPROJ", &spec, drawn, || {
                    Request::Projected { parent, toward, at }
                }) {
                    Ok(contents) => contents,
                    Err(waiting) => return waiting,
                };
                self.push_undo_snapshot(i, "VIEWPROJ");
                self.ensure_view_styles(i);
                let mut spec = spec;
                spec.id = self.next_view_id(i);
                match self.place_view(i, spec, at, contents) {
                    Ok(_) => {
                        self.finish_view_edit(i);
                        self.command_line
                            .push_output(&crate::t!("VIEWPROJ: projected view placed."));
                    }
                    Err(error) => self
                        .command_line
                        .push_error(&crate::tf!("VIEWPROJ: {}.", error)),
                }
                self.start_viewproj(i, Some(parent))
            }
            Request::Section { parent, a, b, at } => {
                let picked = at;
                let views = self.placed_views(i);
                let Some(parent_view) = views.iter().find(|v| v.handle == parent).cloned() else {
                    self.command_line
                        .push_error(&crate::t!("VIEWSECTION: the parent view is gone."));
                    return Task::none();
                };
                let label = self.next_label(i, &views);
                let Some((spec, at)) = section_spec(&parent_view, a, b, at, label) else {
                    self.command_line.push_error(&crate::t!(
                        "VIEWSECTION: the cutting line must have length."
                    ));
                    return Task::none();
                };
                let contents = match self.drawn_or_waiting(i, "VIEWSECTION", &spec, drawn, || {
                    Request::Section {
                        parent,
                        a,
                        b,
                        at: picked,
                    }
                }) {
                    Ok(contents) => contents,
                    Err(waiting) => return waiting,
                };
                self.push_undo_snapshot(i, "VIEWSECTION");
                self.ensure_view_styles(i);
                let mut spec = spec;
                spec.id = self.next_view_id(i);
                match self.place_view(i, spec.clone(), at, contents) {
                    Ok(_) => {
                        let mut cut = spec.clone();
                        cut.kind = ViewKind::Cut;
                        cut.section = spec.id;
                        cut.parent = parent_view.spec.id;
                        cut.id = spec.id + 1;
                        if let Err(error) = self.place_marking(i, cut, parent_view.at) {
                            self.command_line.push_error(&crate::tf!(
                                "VIEWSECTION: the cutting line: {}.",
                                error
                            ));
                        }
                        self.finish_view_edit(i);
                        self.command_line.push_output(&crate::tf!(
                            "VIEWSECTION: section {}-{} placed (scale {}).",
                            spec.label,
                            spec.label,
                            scale_text(spec.ratio())
                        ));
                    }
                    Err(error) => self
                        .command_line
                        .push_error(&crate::tf!("VIEWSECTION: {}.", error)),
                }
                Task::none()
            }
            Request::Detail {
                parent,
                centre,
                radius,
                scale,
                at,
            } => {
                let views = self.placed_views(i);
                let Some(parent_view) = views.iter().find(|v| v.handle == parent).cloned() else {
                    self.command_line
                        .push_error(&crate::t!("VIEWDETAIL: the parent view is gone."));
                    return Task::none();
                };
                let label = self.next_label(i, &views);
                let Some(spec) = detail_spec(&parent_view, centre, radius, scale, label) else {
                    self.command_line
                        .push_error(&crate::t!("VIEWDETAIL: the circle must have a size."));
                    return Task::none();
                };
                let contents =
                    match self.drawn_or_waiting(i, "VIEWDETAIL", &spec, drawn, || Request::Detail {
                        parent,
                        centre,
                        radius,
                        scale,
                        at,
                    }) {
                        Ok(contents) => contents,
                        Err(waiting) => return waiting,
                    };
                self.push_undo_snapshot(i, "VIEWDETAIL");
                self.ensure_view_styles(i);
                let mut spec = spec;
                spec.id = self.next_view_id(i);
                match self.place_view(i, spec.clone(), at, contents) {
                    Ok(_) => {
                        let mut mark = spec.clone();
                        mark.kind = ViewKind::Mark;
                        mark.section = spec.id;
                        mark.parent = parent_view.spec.id;
                        mark.id = spec.id + 1;
                        if let Err(error) = self.place_marking(i, mark, parent_view.at) {
                            self.command_line.push_error(&crate::tf!(
                                "VIEWDETAIL: the detail circle: {}.",
                                error
                            ));
                        }
                        self.finish_view_edit(i);
                        self.command_line.push_output(&crate::tf!(
                            "VIEWDETAIL: detail {} placed (scale {}).",
                            spec.label,
                            scale_text(spec.ratio())
                        ));
                    }
                    Err(error) => self
                        .command_line
                        .push_error(&crate::tf!("VIEWDETAIL: {}.", error)),
                }
                Task::none()
            }
        }
    }

    /// The first identifier free for a detail in a viewport.
    pub(in crate::app) fn next_detail_label(&self, i: usize) -> String {
        self.next_label(i, &self.placed_views(i))
    }

    /// Whether the current layout has a drawing view made by VIEWBASE.
    fn layout_has_views(&self, i: usize) -> bool {
        let layout = self.tabs[i].scene.current_layout_block_handle_pub();
        let views = self.placed_views(i);
        views
            .iter()
            .any(|v| v.owner == layout && !v.spec.kind.is_marking())
    }

    /// The first identifier no section or detail uses yet.
    fn next_label(&self, i: usize, views: &[PlacedView]) -> String {
        let details = super::commands::view_marks::detail_letters(&self.tabs[i].scene);
        LABELS
            .iter()
            .find(|l| {
                !views.iter().any(|v| v.spec.label == **l) && !details.iter().any(|d| d == **l)
            })
            .map(|l| l.to_string())
            .unwrap_or_else(|| format!("S{}", self.next_view_id(i)))
    }

    fn finish_view_edit(&mut self, i: usize) {
        self.tabs[i].dirty = true;
        self.refresh_properties();
    }

    /// VIEWUPDATE: draw every drawing view again from the model (`all`), or only the views
    /// whose model changed. The number of views drawn.
    pub(crate) fn update_drawing_views(&mut self, i: usize, all: bool) -> Result<usize, String> {
        let views = self.views_update(i, all).run(&|| false);
        self.apply_views_update(i, views, all)
    }

    /// What an update of the views of drawing `i` is drawn from.
    fn views_update(&self, i: usize, all: bool) -> ViewsUpdate {
        let mut update = ViewsUpdate {
            models: Vec::new(),
            views: Vec::new(),
            all,
        };
        for view in self.placed_views(i) {
            if view.spec.kind.is_marking() {
                continue;
            }
            let known = update.models.iter().position(|(of, model)| model.is_of(of, &view.spec));
            let group = known.unwrap_or_else(|| {
                let model = self.view_model(i, &view.spec);
                update.models.push((view.spec.sources.clone(), model));
                update.models.len() - 1
            });
            update.views.push((view.handle, view.spec, group));
        }
        update
    }

    /// Put the views `updated` into drawing `i`, with the cutting lines and marks that go with
    /// them (`all` of them for VIEWUPDATE). A view that was erased or defined anew since is
    /// left as it is. The number of views drawn.
    fn apply_views_update(
        &mut self,
        i: usize,
        updated: Vec<UpdatedView>,
        all: bool,
    ) -> Result<usize, String> {
        let views = self.placed_views(i);
        let mut contents: Vec<(Handle, Contents)> = updated
            .into_iter()
            .filter(|u| {
                views
                    .iter()
                    .any(|v| v.handle == u.handle && v.spec == u.spec)
            })
            .map(|u| (u.handle, u.contents))
            .collect();
        if views.is_empty() || (contents.is_empty() && !all) {
            return Ok(0);
        }
        if !contents.is_empty() && contents.iter().all(|(_, drawn)| drawn.is_err()) {
            // Nothing could be drawn, for example of a file that is not there: the drawing
            // stays as it is, with no undo step.
            return Err(contents.swap_remove(0).1.unwrap_err());
        }
        self.push_undo_snapshot(i, "VIEWUPDATE");
        self.ensure_view_styles(i);
        let mut count = 0;
        let mut errors = Vec::new();
        // Views first, then the cutting lines and detail marks drawn on them.
        let mut order: Vec<&PlacedView> = views
            .iter()
            .filter(|v| contents.iter().any(|(handle, _)| *handle == v.handle))
            .collect();
        let redrawn: Vec<(ViewKind, u32)> = order
            .iter()
            .filter(|v| matches!(v.spec.kind, ViewKind::Section | ViewKind::Detail))
            .map(|v| (v.spec.kind, v.spec.id))
            .collect();
        let cuts: Vec<&PlacedView> = views
            .iter()
            .filter(|v| {
                v.spec
                    .kind
                    .marked()
                    .is_some_and(|marked| all || redrawn.contains(&(marked, v.spec.section)))
            })
            // A marking whose own view or parent view was erased has nothing to show.
            .filter(|v| {
                views.iter().any(|s| {
                    Some(s.spec.kind) == v.spec.kind.marked() && s.spec.id == v.spec.section
                }) && views
                    .iter()
                    .any(|p| !p.spec.kind.is_marking() && p.spec.id == v.spec.parent)
            })
            .collect();
        order.extend(cuts);
        for view in order {
            let drawn = match contents
                .iter()
                .position(|(handle, _)| *handle == view.handle)
            {
                Some(at) => contents.swap_remove(at).1,
                None => self.view_contents(i, &view.spec, &views),
            };
            match self.regenerate_view(i, view, &views, drawn) {
                Ok(()) => count += 1,
                Err(error) => errors.push(error),
            }
        }
        self.finish_view_edit(i);
        if let Some(error) = errors.first() {
            return Err(error.clone());
        }
        Ok(count)
    }

    /// Automatic VIEWUPDATE when a layout opens (VIEWUPDATEAUTO on).
    ///
    /// The switch itself stays cheap: with no edit since the last look, or edits on paper
    /// only, it returns before reading a solid. Only an edit that may touch model space (or
    /// a journal that cannot say) leads to the fingerprint comparison.
    pub(crate) fn auto_update_drawing_views(&mut self) -> Task<Message> {
        let i = self.active_tab;
        if self.tabs[i].is_start || !self.in_paper_space(i) {
            return Task::none();
        }
        let tab = &self.tabs[i];
        if let Some((generation, revision, epoch)) = tab.drawing_views_seen {
            if generation == tab.document_generation {
                if revision == tab.edit_revision {
                    return Task::none();
                }
                if !self.model_changed_since(i, epoch) {
                    self.remember_views_seen(i);
                    return Task::none();
                }
            }
        }
        let on = crate::entities::drawing_vars::drawing_variable(
            &self.tabs[i].scene.session.document,
            AUTO_VARIABLE,
        )
        .map_or(true, |value| value.trim() != "0");
        if !on {
            // Views left stale while it was off are compared again once it is on.
            self.tabs[i].drawing_views_seen = None;
            return Task::none();
        }
        if !self.placed_views(i).is_empty() {
            if let Some(started) = self.start_auto_update(i) {
                return started;
            }
            let result = self.update_drawing_views(i, false);
            self.report_auto_update(result);
        }
        self.remember_views_seen(i);
        Task::none()
    }

    fn report_auto_update(&mut self, result: Result<usize, String>) {
        match result {
            Ok(0) => {}
            Ok(n) => self.command_line.push_output(&crate::tf!(
                "VIEWUPDATE: {} view(s) brought up to date with the model.",
                n
            )),
            Err(error) => self
                .command_line
                .push_error(&crate::tf!("VIEWUPDATE: {}.", error)),
        }
    }

    fn report_views_update(&mut self, result: Result<usize, String>) {
        match result {
            Ok(0) => self
                .command_line
                .push_output(&crate::t!("VIEWUPDATE: there are no drawing views.")),
            Ok(n) => self.command_line.push_output(&crate::tf!(
                "VIEWUPDATE: {} view(s) drawn again from the model.",
                n
            )),
            Err(error) => self
                .command_line
                .push_error(&crate::tf!("VIEWUPDATE: {}.", error)),
        }
    }

    /// The edit revision and geometry epoch the drawing views were last compared at.
    fn remember_views_seen(&mut self, i: usize) {
        let tab = &mut self.tabs[i];
        tab.drawing_views_seen = Some((
            tab.document_generation,
            tab.edit_revision,
            tab.scene.epochs.geometry_epoch,
        ));
    }

    /// Whether anything outside the paper layouts changed after `epoch`. An entity that is
    /// gone, or a change journal that no longer reaches back that far, counts as a change.
    fn model_changed_since(&self, i: usize, epoch: u64) -> bool {
        let scene = &self.tabs[i].scene;
        let Some(changes) = scene.replay_since(epoch) else {
            return true;
        };
        if changes.is_empty() {
            return false;
        }
        let paper: Vec<Handle> = scene
            .layout_names()
            .iter()
            .filter(|name| !name.eq_ignore_ascii_case("Model"))
            .map(|name| scene.layout_block_handle(name))
            .collect();
        let doc = &scene.session.document;
        changes.iter().any(|(handle, _)| {
            doc.get_entity(*handle).map_or(true, |entity| {
                !paper.contains(&entity.common().owner_handle)
            })
        })
    }

    /// Place a base view of the solids among `picked` (of all of them when there is none).
    fn start_base_view(&mut self, i: usize, picked: &[Handle]) -> Task<Message> {
        let (info, switched) = match self.drawing_view_start(i, "VIEWBASE") {
            Ok(found) => found,
            Err(task) => return task,
        };
        let command = BaseCommand::new(info, self.first_angle_default(i), picked);
        self.command_line.push_info(&command.prompt());
        self.tabs[i].active_cmd = Some(Box::new(command));
        Task::batch([switched, self.finish_dispatch("VIEWBASE")])
    }

    /// [`Self::model_info`] for command `name`: a base view needs solids, the others need
    /// something a view can be made from.
    fn view_info(&self, i: usize, name: &str) -> Option<ModelInfo> {
        self.model_info(i)
            .filter(|info| name != "VIEWBASE" || !info.solids.is_empty())
    }

    fn start_viewproj(&mut self, i: usize, parent: Option<Handle>) -> Task<Message> {
        let Some(info) = self.model_info(i) else {
            return Task::none();
        };
        let command = ProjectCommand::new(info, parent);
        self.command_line.push_info(&command.prompt());
        self.tabs[i].active_cmd = Some(Box::new(command));
        self.finish_dispatch("VIEWPROJ")
    }

    /// Start a drawing-view command on a layout: from model space it switches to the first
    /// layout first. The model's facts and the task of the switch.
    fn drawing_view_start(
        &mut self,
        i: usize,
        name: &str,
    ) -> Result<(ModelInfo, Task<Message>), Task<Message>> {
        if self.tabs[i].is_start {
            return Err(Task::none());
        }
        let mut task = Task::none();
        if !self.in_paper_space(i) {
            let session = &self.tabs[i].scene.session;
            if !session.current_layout.eq_ignore_ascii_case("Model") {
                self.command_line.push_error(&crate::tf!(
                    "{}: work in paper space: double-click outside the viewports (PSPACE) and run {} again.",
                    name,
                    name
                ));
                return Err(Task::none());
            }
            if self.view_info(i, name).is_none() {
                self.command_line.push_error(&crate::tf!(
                    "{}: there are no 3D solids in model space.",
                    name
                ));
                return Err(Task::none());
            }
            let layouts = self.tabs[i].scene.layout_names();
            let Some(first) = layouts
                .into_iter()
                .find(|n| !n.eq_ignore_ascii_case("Model"))
            else {
                self.command_line
                    .push_error(&crate::tf!("{}: the drawing has no layout.", name));
                return Err(Task::none());
            };
            task = self.on_layout_switch(first);
            if !self.in_paper_space(i) {
                self.command_line.push_error(&crate::tf!(
                    "{}: could not open a layout in paper space.",
                    name
                ));
                return Err(task);
            }
        }
        match self.view_info(i, name) {
            Some(info) => Ok((info, task)),
            None => {
                self.command_line.push_error(&crate::tf!(
                    "{}: there are no 3D solids in model space.",
                    name
                ));
                Err(task)
            }
        }
    }
}

impl ViewSpec {
    fn frame_name(&self) -> String {
        Orientation::ALL
            .iter()
            .find(|o| {
                let f = o.frame();
                f.d.distance(self.frame.d) < 1e-9 && f.x.distance(self.frame.x) < 1e-9
            })
            .map_or_else(
                || crate::t!("custom").into_owned(),
                |o| crate::t!(o.name()).into_owned(),
            )
    }
}

/// The definition of a view projected from `parent` towards compass direction `toward`.
fn projected_spec(parent: &ViewSpec, toward: (i32, i32)) -> Option<ViewSpec> {
    let (sx, sy) = (toward.0 as f64, toward.1 as f64);
    let isometric = sx != 0.0 && sy != 0.0;
    let frame = if isometric {
        corner_frame(&parent.frame, sx, sy)?
    } else {
        folded_frame(&parent.frame, DVec2::new(sx, sy), parent.first_angle)?
    };
    let mut spec = ViewSpec::new(ViewKind::Projected, frame, parent.anchor, parent.scale);
    spec.parent = parent.id;
    spec.first_angle = parent.first_angle;
    spec.sources = parent.sources.clone();
    spec.ifc = parent.ifc.as_ref().map(IfcSource::whole);
    // Isometric views show what is seen; orthographic ones keep the parent's choice.
    spec.hidden = parent.hidden && !isometric;
    Some(spec)
}

/// The definition of the full section cut along paper line `a`–`b` through `parent`, placed
/// towards paper point `at`, and the aligned paper point the view goes to.
fn section_spec(
    parent: &PlacedView,
    a: DVec2,
    b: DVec2,
    at: DVec2,
    label: String,
) -> Option<(ViewSpec, DVec2)> {
    let along = (b - a).try_normalize()?;
    let normal = DVec2::new(-along.y, along.x);
    let side = if (at - a).dot(normal) >= 0.0 {
        1.0
    } else {
        -1.0
    };
    let toward = normal * side;
    // A section is drawn upright. Where folding it out by the projection type would turn it
    // upside down (first angle below a plan), it is seen from the other side, which keeps it
    // upright and in line with its parent; the arrows on the cutting line show the way it
    // looks.
    let mut frame = folded_frame(&parent.spec.frame, toward, parent.spec.first_angle)?;
    if frame.y.z < -1e-9 {
        frame = folded_frame(&parent.spec.frame, toward, !parent.spec.first_angle)?;
    }
    let model = |p: DVec2| {
        parent.spec.anchor
            + parent
                .spec
                .frame
                .model_dir((p - parent.at) / parent.spec.scale)
    };
    let mut spec = ViewSpec::new(
        ViewKind::Section,
        frame,
        parent.spec.anchor,
        parent.spec.scale,
    );
    spec.parent = parent.spec.id;
    spec.first_angle = parent.spec.first_angle;
    spec.sources = parent.spec.sources.clone();
    spec.ifc = parent.spec.ifc.as_ref().map(IfcSource::whole);
    spec.hidden = false;
    spec.cut_origin = model(a);
    spec.cut_ends = [model(a), model(b)];
    spec.label = label;
    // In projection with the parent: only the distance away from it is free.
    let aligned = parent.at + toward * (at - parent.at).dot(toward);
    Some((spec, aligned))
}

/// The definition of the detail of `parent` inside the paper circle of `radius` round
/// `centre`, drawn at `scale`. The detail looks the way its parent does; its insertion point
/// shows the circle's centre.
fn detail_spec(
    parent: &PlacedView,
    centre: DVec2,
    radius: f64,
    scale: f64,
    label: String,
) -> Option<ViewSpec> {
    if !(radius > 1e-9 && radius.is_finite() && scale > 0.0 && scale.is_finite()) {
        return None;
    }
    let p = &parent.spec;
    let middle = p.anchor + p.frame.model_dir((centre - parent.at) / p.scale);
    let mut spec = ViewSpec::new(ViewKind::Detail, p.frame, middle, scale);
    spec.parent = p.id;
    spec.first_angle = p.first_angle;
    spec.sources = p.sources.clone();
    spec.ifc = p.ifc.clone();
    spec.hidden = p.hidden;
    spec.cut_origin = middle;
    spec.cut_ends = [middle, middle + p.frame.x * (radius / p.scale)];
    spec.label = label;
    Some(spec)
}

/// The scale a detail of a view at `parent` gets unless one is typed: twice its parent's.
pub(crate) fn default_detail_scale(parent: f64) -> f64 {
    parent * 2.0
}

// ---------------------------------------------------------------------------------------------
// Interactive commands
// ---------------------------------------------------------------------------------------------

pub(in crate::app) fn circle_wire(centre: DVec2, radius: f64) -> crate::scene::WireModel {
    let points = (0..=64)
        .map(|k| {
            let a = std::f64::consts::TAU * k as f64 / 64.0;
            [
                centre.x + radius * a.cos(),
                centre.y + radius * a.sin(),
                0.0,
            ]
        })
        .collect();
    crate::scene::WireModel::solid_f64(
        "drawing_view_detail".into(),
        points,
        crate::scene::WireModel::CYAN,
        false,
    )
}

fn rectangle_wire(lo: DVec2, hi: DVec2) -> crate::scene::WireModel {
    let points = vec![
        [lo.x, lo.y, 0.0],
        [hi.x, lo.y, 0.0],
        [hi.x, hi.y, 0.0],
        [lo.x, hi.y, 0.0],
        [lo.x, lo.y, 0.0],
    ];
    crate::scene::WireModel::solid_f64(
        "drawing_view_preview".into(),
        points,
        crate::scene::WireModel::CYAN,
        false,
    )
}

/// VIEWBASE's first step in a model of several solids: which of them the view shows.
struct SolidsCommand {
    solids: Vec<Handle>,
    picked: Vec<Handle>,
    /// The layout to go back to, when the command was started on one.
    layout: Option<String>,
}

impl CadCommand for SolidsCommand {
    fn name(&self) -> &'static str {
        "VIEWBASE"
    }

    fn prompt(&self) -> String {
        crate::t!("VIEWBASE  Select the solids to show, or press Enter for all of them:")
            .into_owned()
    }

    fn on_point(&mut self, _pt: DVec3) -> CmdResult {
        CmdResult::NeedPoint
    }

    fn on_enter(&mut self) -> CmdResult {
        if !self.picked.is_empty() && !self.picked.iter().any(|h| self.solids.contains(h)) {
            return CmdResult::ReportError(
                crate::t!("There is no 3D solid among the selected objects.").into_owned(),
            );
        }
        hand_over(Request::Solids {
            picked: std::mem::take(&mut self.picked),
            layout: self.layout.take(),
        })
    }

    fn selection_gathering(&self) -> Option<&dyn crate::command::SelectionGathering> {
        Some(self)
    }

    fn selection_gathering_mut(&mut self) -> Option<&mut dyn crate::command::SelectionGathering> {
        Some(self)
    }
}

impl crate::command::SelectionGathering for SolidsCommand {
    fn is_selection_gathering(&self) -> bool {
        true
    }

    fn on_selection_complete(&mut self, handles: Vec<Handle>) -> CmdResult {
        self.picked = handles;
        CmdResult::NeedPoint
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BaseStep {
    Location,
    Orientation,
    Scale,
    Hidden,
}

/// VIEWBASE: place a base view of the model on the layout, then its projected views.
pub(crate) struct BaseCommand {
    info: ModelInfo,
    orientation: Orientation,
    scale: f64,
    /// Whether the scale was typed (it no longer follows the orientation).
    scale_set: bool,
    hidden: Option<bool>,
    first_angle: bool,
    /// The solids the view is made of.
    sources: Vec<Handle>,
    /// Show the whole model instead, solids added to it later too.
    entire: bool,
    step: BaseStep,
}

impl BaseCommand {
    /// `picked` are the entities selected before the command: the view shows the solids among
    /// them, or every solid there is now when there is none.
    pub fn new(info: ModelInfo, first_angle: bool, picked: &[Handle]) -> Self {
        let mut all: Vec<Handle> = info.solids.iter().map(|(handle, ..)| *handle).collect();
        // The bodies of one block reference share its handle.
        all.dedup();
        let chosen: Vec<Handle> = all.iter().copied().filter(|h| picked.contains(h)).collect();
        let mut command = Self {
            info,
            sources: if chosen.is_empty() { all } else { chosen },
            entire: false,
            orientation: Orientation::Front,
            scale: 1.0,
            scale_set: false,
            hidden: None,
            first_angle,
            step: BaseStep::Location,
        };
        command.fit_scale();
        command
    }

    /// The solids the view shows, as its definition keeps them: empty for the whole model.
    fn shown(&self) -> &[Handle] {
        if self.entire {
            &[]
        } else {
            &self.sources
        }
    }

    fn fit_scale(&mut self) {
        if self.scale_set {
            return;
        }
        let frame = self.orientation.frame();
        let (lo, hi) = paper_box(
            &self.info.corners(self.shown()),
            &frame,
            self.info.anchor(self.shown()),
            1.0,
        );
        // A base view takes up to about a third of the sheet, leaving room for its projections.
        self.scale = default_scale(hi - lo, self.info.room * 0.35);
    }

    fn hidden(&self) -> bool {
        self.hidden.unwrap_or(!self.orientation.is_isometric())
    }

    fn spec(&self) -> ViewSpec {
        let mut spec = ViewSpec::new(
            ViewKind::Base,
            self.orientation.frame(),
            self.info.anchor(self.shown()),
            self.scale,
        );
        spec.sources = self.shown().to_vec();
        spec.hidden = self.hidden();
        spec.first_angle = self.first_angle;
        spec
    }
}

impl CadCommand for BaseCommand {
    fn name(&self) -> &'static str {
        "VIEWBASE"
    }

    fn prompt(&self) -> String {
        match self.step {
            BaseStep::Location => crate::tf!(
                "VIEWBASE  Specify location of base view or [Orientation/Scale/Hidden lines/Projection/Entire model] <{}, {}, {}, {}>:",
                crate::t!(self.orientation.name()),
                scale_text(self.scale),
                if self.hidden() { crate::t!("visible and hidden") } else { crate::t!("visible only") },
                if self.first_angle { crate::t!("first angle") } else { crate::t!("third angle") }
            )
            .into_owned(),
            BaseStep::Orientation => crate::tf!(
                "VIEWBASE  Select orientation [Front/Top/Bottom/Left/Right/BAck/SW/SE/NE/NW] <{}>:",
                crate::t!(self.orientation.name())
            )
            .into_owned(),
            BaseStep::Scale => crate::tf!("VIEWBASE  Enter scale (1:10, 2:1 or a factor) <{}>:", scale_text(self.scale)).into_owned(),
            BaseStep::Hidden => {
                crate::t!("VIEWBASE  Select style [Visible and hidden lines/visible Only] <Visible and hidden>:").into_owned()
            }
        }
    }

    fn options(&self) -> Vec<CmdOption> {
        match self.step {
            BaseStep::Location => vec![
                CmdOption::new("Orientation", "O"),
                CmdOption::new("Scale", "S"),
                CmdOption::new("Hidden lines", "H"),
                CmdOption::new("Projection", "P"),
                CmdOption::new("Entire model", "E"),
            ],
            BaseStep::Orientation => Orientation::ALL
                .iter()
                .map(|o| CmdOption::new(o.name(), o.keyword()))
                .collect(),
            BaseStep::Hidden => vec![
                CmdOption::new("Visible and hidden lines", "V"),
                CmdOption::new("visible Only", "OV"),
            ],
            BaseStep::Scale => Vec::new(),
        }
    }

    fn input_kind(&self) -> crate::command::InputKind {
        match self.step {
            BaseStep::Location => crate::command::InputKind::Point,
            _ => crate::command::InputKind::SingleToken,
        }
    }

    fn point_step_accepts_keywords(&self) -> bool {
        self.step == BaseStep::Location
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        if self.step != BaseStep::Location {
            return CmdResult::NeedPoint;
        }
        hand_over(Request::Base {
            spec: self.spec(),
            at: pt.truncate(),
        })
    }

    fn on_enter(&mut self) -> CmdResult {
        match self.step {
            BaseStep::Location => CmdResult::Cancel,
            _ => {
                self.step = BaseStep::Location;
                CmdResult::NeedPoint
            }
        }
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let keyword = text.trim().to_ascii_uppercase();
        if keyword.is_empty() {
            return Some(self.on_enter());
        }
        Some(match self.step {
            BaseStep::Location => match keyword.as_str() {
                "O" | "ORIENTATION" => {
                    self.step = BaseStep::Orientation;
                    CmdResult::NeedPoint
                }
                "S" | "SCALE" => {
                    self.step = BaseStep::Scale;
                    CmdResult::NeedPoint
                }
                "H" | "HIDDEN" => {
                    self.step = BaseStep::Hidden;
                    CmdResult::NeedPoint
                }
                "P" | "PROJECTION" => {
                    self.first_angle = !self.first_angle;
                    CmdResult::ReportMessage(
                        if self.first_angle {
                            crate::t!("Projection: first angle.")
                        } else {
                            crate::t!("Projection: third angle.")
                        }
                        .into_owned(),
                    )
                }
                "E" | "ENTIRE" => {
                    self.entire = !self.entire;
                    self.fit_scale();
                    CmdResult::ReportMessage(
                        if self.entire {
                            crate::t!("The views show the entire model, solids added later too.")
                        } else {
                            crate::t!("The views show only the solids chosen now.")
                        }
                        .into_owned(),
                    )
                }
                _ => CmdResult::ReportError(
                    crate::t!("Point or option keyword required.").into_owned(),
                ),
            },
            BaseStep::Orientation => match Orientation::parse(&keyword) {
                Some(orientation) => {
                    self.orientation = orientation;
                    self.fit_scale();
                    self.step = BaseStep::Location;
                    CmdResult::NeedPoint
                }
                None => CmdResult::ReportError(crate::t!("Unknown orientation.").into_owned()),
            },
            BaseStep::Scale => match parse_scale(&keyword) {
                Some(scale) => {
                    self.scale = scale;
                    self.scale_set = true;
                    self.step = BaseStep::Location;
                    CmdResult::NeedPoint
                }
                None => CmdResult::ReportError(
                    crate::t!("Enter a scale such as 1:10, 2:1 or 0.1.").into_owned(),
                ),
            },
            BaseStep::Hidden => {
                match keyword.as_str() {
                    "V" | "VH" | "VISIBLE" => self.hidden = Some(true),
                    "OV" | "O" | "ONLY" => self.hidden = Some(false),
                    _ => {
                        return Some(CmdResult::ReportError(
                            crate::t!("Enter V or O.").into_owned(),
                        ))
                    }
                }
                self.step = BaseStep::Location;
                CmdResult::NeedPoint
            }
        })
    }

    fn on_preview_wires(&mut self, pt: DVec3) -> Vec<crate::scene::WireModel> {
        if self.step != BaseStep::Location {
            return Vec::new();
        }
        let (lo, hi) = paper_box(
            &self.info.corners(self.shown()),
            &self.orientation.frame(),
            self.info.anchor(self.shown()),
            self.scale,
        );
        vec![rectangle_wire(pt.truncate() + lo, pt.truncate() + hi)]
    }
}

/// VIEWPROJ: place projected views of a view.
pub(crate) struct ProjectCommand {
    info: ModelInfo,
    parent: Option<usize>,
}

impl ProjectCommand {
    pub fn new(info: ModelInfo, parent: Option<Handle>) -> Self {
        let parent = parent.and_then(|h| {
            info.views
                .iter()
                .position(|v| v.handle == h && !v.spec.kind.is_marking())
        });
        Self { info, parent }
    }

    fn placement(&self, pt: DVec2) -> Option<((i32, i32), DVec2, ViewSpec)> {
        let parent = &self.info.views[self.parent?];
        let toward = compass(pt - parent.at)?;
        let spec = projected_spec(&parent.spec, toward)?;
        let at = match toward {
            (0, _) => DVec2::new(parent.at.x, pt.y),
            (_, 0) => DVec2::new(pt.x, parent.at.y),
            _ => pt,
        };
        Some((toward, at, spec))
    }
}

impl CadCommand for ProjectCommand {
    fn name(&self) -> &'static str {
        "VIEWPROJ"
    }

    fn prompt(&self) -> String {
        if self.parent.is_none() {
            crate::t!("VIEWPROJ  Select parent view:").into_owned()
        } else {
            crate::t!("VIEWPROJ  Specify location of projected view or <eXit>:").into_owned()
        }
    }

    fn options(&self) -> Vec<CmdOption> {
        if self.parent.is_some() {
            vec![CmdOption::new("eXit", "X")]
        } else {
            Vec::new()
        }
    }

    fn needs_entity_pick(&self) -> bool {
        self.parent.is_none()
    }

    fn on_entity_pick(&mut self, handle: Handle, _pt: DVec3) -> CmdResult {
        match self
            .info
            .views
            .iter()
            .position(|v| v.handle == handle && !v.spec.kind.is_marking())
        {
            Some(index) => {
                self.parent = Some(index);
                CmdResult::NeedPoint
            }
            None => CmdResult::ReportError(
                crate::t!("That is not a drawing view. Select a view made by VIEWBASE.")
                    .into_owned(),
            ),
        }
    }

    fn point_step_accepts_keywords(&self) -> bool {
        self.parent.is_some()
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        let Some((toward, at, _)) = self.placement(pt.truncate()) else {
            return CmdResult::NeedPoint;
        };
        let parent = self.info.views[self.parent.unwrap()].handle;
        hand_over(Request::Projected { parent, toward, at })
    }

    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Done
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let keyword = text.trim().to_ascii_uppercase();
        Some(match keyword.as_str() {
            "" | "X" | "EXIT" => CmdResult::Done,
            _ => {
                CmdResult::ReportError(crate::t!("Point or option keyword required.").into_owned())
            }
        })
    }

    fn on_preview_wires(&mut self, pt: DVec3) -> Vec<crate::scene::WireModel> {
        let Some((_, at, spec)) = self.placement(pt.truncate()) else {
            return Vec::new();
        };
        let (lo, hi) = paper_box(
            &self.info.corners_of(&spec),
            &spec.frame,
            spec.anchor,
            spec.scale,
        );
        vec![rectangle_wire(at + lo, at + hi)]
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum SectionStep {
    Parent,
    Start,
    End(DVec2),
    Place(DVec2, DVec2),
}

/// VIEWSECTION: cut a full section through a view and place it.
pub(crate) struct SectionCommand {
    info: ModelInfo,
    parent: Option<usize>,
    step: SectionStep,
}

impl SectionCommand {
    pub fn new(info: ModelInfo, parent: Option<Handle>) -> Self {
        let parent = parent.and_then(|h| {
            info.views
                .iter()
                .position(|v| v.handle == h && !v.spec.kind.is_marking())
        });
        Self {
            info,
            parent,
            step: if parent.is_some() {
                SectionStep::Start
            } else {
                SectionStep::Parent
            },
        }
    }
}

impl CadCommand for SectionCommand {
    fn name(&self) -> &'static str {
        "VIEWSECTION"
    }

    fn prompt(&self) -> String {
        match self.step {
            SectionStep::Parent => crate::t!("VIEWSECTION  Select parent view:").into_owned(),
            SectionStep::Start => {
                crate::t!("VIEWSECTION  Specify start point of the cutting line:").into_owned()
            }
            SectionStep::End(_) => {
                crate::t!("VIEWSECTION  Specify end point of the cutting line:").into_owned()
            }
            SectionStep::Place(..) => {
                crate::t!("VIEWSECTION  Specify location of section view:").into_owned()
            }
        }
    }

    fn needs_entity_pick(&self) -> bool {
        self.step == SectionStep::Parent
    }

    fn on_entity_pick(&mut self, handle: Handle, _pt: DVec3) -> CmdResult {
        match self
            .info
            .views
            .iter()
            .position(|v| v.handle == handle && !v.spec.kind.is_marking())
        {
            Some(index) => {
                self.parent = Some(index);
                self.step = SectionStep::Start;
                CmdResult::NeedPoint
            }
            None => CmdResult::ReportError(
                crate::t!("That is not a drawing view. Select a view made by VIEWBASE.")
                    .into_owned(),
            ),
        }
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        let p = pt.truncate();
        match self.step {
            SectionStep::Parent => CmdResult::NeedPoint,
            SectionStep::Start => {
                self.step = SectionStep::End(p);
                CmdResult::NeedPoint
            }
            SectionStep::End(a) => {
                if a.distance(p) < 1e-9 {
                    return CmdResult::ReportError(
                        crate::t!("The end point must differ from the start point.").into_owned(),
                    );
                }
                self.step = SectionStep::Place(a, p);
                CmdResult::NeedPoint
            }
            SectionStep::Place(a, b) => {
                let parent = self.info.views[self.parent.unwrap()].handle;
                hand_over(Request::Section {
                    parent,
                    a,
                    b,
                    at: p,
                })
            }
        }
    }

    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn on_preview_wires(&mut self, pt: DVec3) -> Vec<crate::scene::WireModel> {
        let p = pt.truncate();
        match self.step {
            SectionStep::End(a) => vec![crate::scene::WireModel::solid_f64(
                "drawing_view_cut".into(),
                vec![[a.x, a.y, 0.0], [p.x, p.y, 0.0]],
                crate::scene::WireModel::CYAN,
                false,
            )],
            SectionStep::Place(a, b) => {
                let parent = &self.info.views[self.parent.unwrap()];
                let Some((spec, at)) = section_spec(parent, a, b, p, String::new()) else {
                    return Vec::new();
                };
                let (lo, hi) = paper_box(
                    &self.info.corners_of(&spec),
                    &spec.frame,
                    spec.anchor,
                    spec.scale,
                );
                vec![
                    crate::scene::WireModel::solid_f64(
                        "drawing_view_cut".into(),
                        vec![[a.x, a.y, 0.0], [b.x, b.y, 0.0]],
                        crate::scene::WireModel::CYAN,
                        false,
                    ),
                    rectangle_wire(at + lo, at + hi),
                ]
            }
            _ => Vec::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum DetailStep {
    Parent,
    Centre,
    Radius(DVec2),
    Place(DVec2, f64),
    Scale(DVec2, f64),
}

/// VIEWDETAIL: circle part of a view and place it enlarged.
pub(crate) struct DetailCommand {
    info: ModelInfo,
    parent: Option<usize>,
    /// The viewports of the layout, which can be the parent too.
    viewports: Vec<Handle>,
    /// The detail's scale once typed; twice the parent's until then.
    scale: Option<f64>,
    step: DetailStep,
}

impl DetailCommand {
    pub fn new(info: ModelInfo, parent: Option<Handle>) -> Self {
        let parent = parent.and_then(|h| {
            info.views
                .iter()
                .position(|v| v.handle == h && detail_parent(&v.spec).is_ok())
        });
        Self {
            info,
            parent,
            viewports: Vec::new(),
            scale: None,
            step: if parent.is_some() {
                DetailStep::Centre
            } else {
                DetailStep::Parent
            },
        }
    }

    fn scale(&self) -> f64 {
        self.scale.unwrap_or_else(|| {
            let parent = self.parent.map_or(1.0, |k| self.info.views[k].spec.scale);
            default_detail_scale(parent)
        })
    }

    /// `scale` as it is written on the sheet.
    fn written(&self, scale: f64) -> f64 {
        scale / self.parent.map_or(1.0, |k| self.info.views[k].spec.scale_of(1.0))
    }

    fn parent_scale(&self) -> f64 {
        self.parent.map_or(1.0, |k| self.info.views[k].spec.scale)
    }
}

/// Whether a detail can be taken of `spec`: of any view but a section (its hatch is not cut
/// to the circle yet) and of no marking.
fn detail_parent(spec: &ViewSpec) -> Result<(), String> {
    match spec.kind {
        ViewKind::Cut | ViewKind::Mark => Err(crate::t!(
            "That is not a drawing view. Select a view made by VIEWBASE."
        )
        .into_owned()),
        ViewKind::Section => Err(crate::t!(
            "A detail of a section view is not supported yet; take it from the view the section was cut from."
        )
        .into_owned()),
        _ => Ok(()),
    }
}

impl CadCommand for DetailCommand {
    fn name(&self) -> &'static str {
        "VIEWDETAIL"
    }

    fn prompt(&self) -> String {
        match self.step {
            DetailStep::Parent => crate::t!("VIEWDETAIL  Select parent view:").into_owned(),
            DetailStep::Centre => {
                crate::t!("VIEWDETAIL  Specify center point of the detail:").into_owned()
            }
            DetailStep::Radius(_) => {
                crate::t!("VIEWDETAIL  Specify radius of the detail circle:").into_owned()
            }
            DetailStep::Place(..) => crate::tf!(
                "VIEWDETAIL  Specify location of detail view or [Scale] <{}>:",
                scale_text(self.written(self.scale()))
            )
            .into_owned(),
            DetailStep::Scale(..) => crate::tf!(
                "VIEWDETAIL  Enter scale (1:10, 2:1 or a factor) <{}>:",
                scale_text(self.written(self.scale()))
            )
            .into_owned(),
        }
    }

    fn options(&self) -> Vec<CmdOption> {
        match self.step {
            DetailStep::Place(..) => vec![CmdOption::new("Scale", "S")],
            _ => Vec::new(),
        }
    }

    fn input_kind(&self) -> crate::command::InputKind {
        match self.step {
            DetailStep::Scale(..) => crate::command::InputKind::SingleToken,
            _ => crate::command::InputKind::Point,
        }
    }

    fn point_step_accepts_keywords(&self) -> bool {
        matches!(self.step, DetailStep::Radius(_) | DetailStep::Place(..))
    }

    fn needs_entity_pick(&self) -> bool {
        self.step == DetailStep::Parent
    }

    fn on_entity_pick(&mut self, handle: Handle, _pt: DVec3) -> CmdResult {
        if self.viewports.contains(&handle) {
            return super::viewport_details::detail_of(handle);
        }
        let Some(index) = self.info.views.iter().position(|v| v.handle == handle) else {
            return CmdResult::ReportError(
                crate::t!("That is not a drawing view. Select a view made by VIEWBASE.")
                    .into_owned(),
            );
        };
        if let Err(error) = detail_parent(&self.info.views[index].spec) {
            return CmdResult::ReportError(error);
        }
        self.parent = Some(index);
        self.step = DetailStep::Centre;
        CmdResult::NeedPoint
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        let p = pt.truncate();
        match self.step {
            DetailStep::Parent | DetailStep::Scale(..) => CmdResult::NeedPoint,
            DetailStep::Centre => {
                self.step = DetailStep::Radius(p);
                CmdResult::NeedPoint
            }
            DetailStep::Radius(centre) => {
                let radius = centre.distance(p);
                if radius < 1e-9 {
                    return CmdResult::ReportError(
                        crate::t!("The radius must not be zero.").into_owned(),
                    );
                }
                self.step = DetailStep::Place(centre, radius);
                CmdResult::NeedPoint
            }
            DetailStep::Place(centre, radius) => {
                let parent = self.info.views[self.parent.unwrap()].handle;
                hand_over(Request::Detail {
                    parent,
                    centre,
                    radius,
                    scale: self.scale(),
                    at: p,
                })
            }
        }
    }

    fn on_enter(&mut self) -> CmdResult {
        match self.step {
            DetailStep::Scale(centre, radius) => {
                self.step = DetailStep::Place(centre, radius);
                CmdResult::NeedPoint
            }
            _ => CmdResult::Cancel,
        }
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let keyword = text.trim().to_ascii_uppercase();
        if keyword.is_empty() {
            return Some(self.on_enter());
        }
        Some(match self.step {
            DetailStep::Radius(centre) => match keyword.parse::<f64>() {
                Ok(radius) if radius > 0.0 && radius.is_finite() => {
                    self.step = DetailStep::Place(centre, radius);
                    CmdResult::NeedPoint
                }
                _ => CmdResult::ReportError(
                    crate::t!("Enter a radius greater than zero, or pick a point on the circle.")
                        .into_owned(),
                ),
            },
            DetailStep::Place(centre, radius) => match keyword.as_str() {
                "S" | "SCALE" => {
                    self.step = DetailStep::Scale(centre, radius);
                    CmdResult::NeedPoint
                }
                _ => CmdResult::ReportError(
                    crate::t!("Point or option keyword required.").into_owned(),
                ),
            },
            DetailStep::Scale(centre, radius) => match parse_scale(&keyword) {
                Some(scale) => {
                    // Typed as it is written on the sheet.
                    self.scale = Some(scale / self.written(1.0));
                    self.step = DetailStep::Place(centre, radius);
                    CmdResult::NeedPoint
                }
                None => CmdResult::ReportError(
                    crate::t!("Enter a scale such as 1:10, 2:1 or 0.1.").into_owned(),
                ),
            },
            _ => {
                CmdResult::ReportError(crate::t!("Point or option keyword required.").into_owned())
            }
        })
    }

    fn on_preview_wires(&mut self, pt: DVec3) -> Vec<crate::scene::WireModel> {
        let p = pt.truncate();
        match self.step {
            DetailStep::Radius(centre) => vec![circle_wire(centre, centre.distance(p))],
            DetailStep::Place(centre, radius) => {
                let grown = radius * self.scale() / self.parent_scale();
                vec![circle_wire(centre, radius), circle_wire(p, grown)]
            }
            _ => Vec::new(),
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Command starts
// ---------------------------------------------------------------------------------------------

fn start_viewbase(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    // Read before the switch to the layout, which has its own selection.
    let picked: Vec<Handle> = app.tabs[i]
        .scene
        .selected_entities()
        .iter()
        .map(|(handle, _)| *handle)
        .collect();
    let mut solids: Vec<Handle> = app
        .model_info(i)
        .map(|info| info.solids.iter().map(|(handle, ..)| *handle).collect())
        .unwrap_or_default();
    solids.dedup();
    let in_model = app.tabs[i]
        .scene
        .session
        .current_layout
        .eq_ignore_ascii_case("Model");
    let chosen = solids.iter().any(|handle| picked.contains(handle));
    if solids.len() > 1 && !chosen && (in_model || app.in_paper_space(i)) {
        // Which of them the view shows is asked in model space, where they can be picked.
        let layout = app.tabs[i].scene.session.current_layout.clone();
        let (layout, switched) = if in_model {
            (None, Task::none())
        } else {
            (Some(layout), app.on_layout_switch("Model".into()))
        };
        app.tabs[i].scene.session.deselect_all();
        let command = SolidsCommand {
            solids,
            picked: Vec::new(),
            layout,
        };
        app.command_line.push_info(&command.prompt());
        app.tabs[i].active_cmd = Some(Box::new(command));
        return Some(Task::batch([switched, app.finish_dispatch(command_text)]));
    }
    Some(app.start_base_view(i, &picked))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["VIEWBASE"],
    start_viewbase
));

/// The drawing view selected before the command started, if one is.
fn preselected_view(app: &OpenCADStudio, i: usize, info: &ModelInfo) -> Option<Handle> {
    app.tabs[i]
        .scene
        .selected_entities()
        .iter()
        .map(|(h, _)| *h)
        .find(|h| {
            info.views
                .iter()
                .any(|v| v.handle == *h && !v.spec.kind.is_marking())
        })
}

fn start_viewproj_command(
    app: &mut OpenCADStudio,
    command_text: &str,
    i: usize,
) -> Option<Task<Message>> {
    let (info, switched) = match app.drawing_view_start(i, "VIEWPROJ") {
        Ok(found) => found,
        Err(task) => return Some(task),
    };
    if info.views.is_empty() {
        app.command_line.push_error(&crate::t!(
            "VIEWPROJ: there is no drawing view yet; make one with VIEWBASE."
        ));
        return Some(switched);
    }
    let parent = preselected_view(app, i, &info);
    app.tabs[i].scene.session.deselect_all();
    let command = ProjectCommand::new(info, parent);
    app.command_line.push_info(&command.prompt());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(Task::batch([switched, app.finish_dispatch(command_text)]))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["VIEWPROJ"],
    start_viewproj_command
));

fn start_viewsection(
    app: &mut OpenCADStudio,
    command_text: &str,
    i: usize,
) -> Option<Task<Message>> {
    let (info, switched) = match app.drawing_view_start(i, "VIEWSECTION") {
        Ok(found) => found,
        Err(task) => return Some(task),
    };
    if info.views.is_empty() {
        app.command_line.push_error(&crate::t!(
            "VIEWSECTION: there is no drawing view yet; make one with VIEWBASE."
        ));
        return Some(switched);
    }
    let parent = preselected_view(app, i, &info);
    app.tabs[i].scene.session.deselect_all();
    let command = SectionCommand::new(info, parent);
    app.command_line.push_info(&command.prompt());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(Task::batch([switched, app.finish_dispatch(command_text)]))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["VIEWSECTION"],
    start_viewsection
));

fn start_viewdetail(
    app: &mut OpenCADStudio,
    command_text: &str,
    i: usize,
) -> Option<Task<Message>> {
    // Of the model, or of what a viewport shows. On a layout with drawing views
    // the parent is asked for: it is one of them or a viewport.
    if !app.tabs[i].is_start && !(app.in_paper_space(i) && app.layout_has_views(i)) {
        return Some(super::viewport_details::start(app, i, None));
    }
    let (info, switched) = match app.drawing_view_start(i, "VIEWDETAIL") {
        Ok(found) => found,
        Err(task) => return Some(task),
    };
    if info.views.is_empty() {
        app.command_line.push_error(&crate::t!(
            "VIEWDETAIL: there is no drawing view yet; make one with VIEWBASE."
        ));
        return Some(switched);
    }
    let parent = preselected_view(app, i, &info);
    app.tabs[i].scene.session.deselect_all();
    let mut command = DetailCommand::new(info, parent);
    command.viewports = app.tabs[i].scene.layout_viewport_handles();
    app.command_line.push_info(&command.prompt());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(Task::batch([switched, app.finish_dispatch(command_text)]))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["VIEWDETAIL"],
    start_viewdetail
));

fn start_viewupdate(
    app: &mut OpenCADStudio,
    command_text: &str,
    i: usize,
) -> Option<Task<Message>> {
    if app.tabs[i].is_start {
        return Some(Task::none());
    }
    if let Some(waiting) = app.start_views_update(i) {
        return Some(waiting);
    }
    let result = app.update_drawing_views(i, true);
    app.report_views_update(result);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["VIEWUPDATE"],
    start_viewupdate
));

fn start_viewupdateauto(
    app: &mut OpenCADStudio,
    command_text: &str,
    i: usize,
) -> Option<Task<Message>> {
    if app.tabs[i].is_start {
        return Some(Task::none());
    }
    let doc = &mut app.tabs[i].scene.session.document;
    let on = crate::entities::drawing_vars::drawing_variable(doc, AUTO_VARIABLE)
        .map_or(true, |v| v.trim() != "0");
    let argument = command_text
        .split_whitespace()
        .nth(1)
        .map(|a| a.to_ascii_uppercase());
    let next = match argument.as_deref() {
        Some("1") | Some("ON") => true,
        Some("0") | Some("OFF") => false,
        _ => !on,
    };
    crate::entities::drawing_vars::set_drawing_variable(
        doc,
        AUTO_VARIABLE,
        if next { "1" } else { "0" },
    );
    app.tabs[i].dirty = true;
    app.command_line.push_output(&if next {
        crate::t!("VIEWUPDATEAUTO: drawing views now update on their own when a layout opens.")
    } else {
        crate::t!(
            "VIEWUPDATEAUTO: drawing views no longer update on their own when a layout opens."
        )
    });
    Some(app.finish_dispatch("VIEWUPDATEAUTO"))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["VIEWUPDATEAUTO"],
    start_viewupdateauto
));
inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "VIEWUPDATEAUTO ",
    start: start_viewupdateauto
});

fn start_run(app: &mut OpenCADStudio, _command_text: &str, i: usize) -> Option<Task<Message>> {
    Some(app.run_view_request(i))
}

inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &[RUN],
    start_run
));

#[path = "drawing_view_ifc.rs"]
mod ifc;
pub(in crate::app) use ifc::IfcViewRequest;
use ifc::{IfcFile, IfcSource};

#[path = "drawing_view_jobs.rs"]
mod jobs;
pub(in crate::app) use jobs::AutoUpdate;
pub(crate) use jobs::ViewJob;

#[cfg(test)]
#[path = "drawing_views_tests.rs"]
mod tests;
