//! The box around an entity.
//!
//! An INSERT is measured by the box of its whole definition: the corners of that box go through
//! the insert and are boxed again. Hidden members and members on layers that are off count,
//! attribute definitions do not, unless they are constant. The attributes of the insert count
//! when they are visible.

use super::{block_objects, entity_to_dxf, find_insert_child, mtext_direction, InsertChild};
use lisp_cad::activex::compute_entity_bbox;
use lisp_cad::bridge::DxfValue;
use ocs_plugin_api::host::codec::entities::{
    AttributeDefinition, AttributeEntity, Ellipse, Insert, MText, Polyline2D, Text,
};
use ocs_plugin_api::host::codec::types::{BoundingBox3D, Matrix3, Vector3};
use ocs_plugin_api::host::Document as CadDocument;
use ocs_plugin_api::host::{EntityType, Handle};
use std::collections::HashMap;
use std::f64::consts::{PI, TAU};

type Corners = ([f64; 3], [f64; 3]);
type EntityMeasurer<'a> = &'a dyn Fn(&EntityType) -> Result<Option<Corners>, String>;

/// Width of a letter by its height, as in `textbox`.
const LETTER: f64 = 0.65;
/// From one line of an MTEXT to the next, by the height of its letters.
const LINE: f64 = 5.0 / 3.0;

/// `None`: no such entity.
#[cfg_attr(not(test), allow(dead_code))]
pub(super) fn of_handle(doc: &CadDocument, handle: u64) -> Option<Result<Corners, String>> {
    of_handle_with_measurer(doc, handle, None)
}

/// `None`: no such entity. When `measure` is provided and supported by the host,
/// text-bearing entities (`TEXT`, `MTEXT`, `ATTRIB`, `ATTDEF`) use the host's
/// glyph-accurate layout extents instead of the fixed-width fallback.
pub(super) fn of_handle_with_measurer(
    doc: &CadDocument,
    handle: u64,
    measure: Option<EntityMeasurer<'_>>,
) -> Option<Result<Corners, String>> {
    let mut boxes = Boxes::new(doc, measure);
    let found = match find_insert_child(doc, handle) {
        Some((insert, InsertChild::Attrib(at))) => {
            boxes.measure_attribute(insert.attributes.get(at)?)
        }
        Some((_, InsertChild::Seqend)) => None,
        None => boxes.entity(doc.get_entity(Handle::new(handle))?),
    };
    Some(
        found
            .map(|b| ([b.min.x, b.min.y, b.min.z], [b.max.x, b.max.y, b.max.z]))
            .ok_or_else(|| "The object has no extents".to_string()),
    )
}

struct Boxes<'a> {
    doc: &'a CadDocument,
    measure: Option<EntityMeasurer<'a>>,
    /// Boxes of the definitions, in their own coordinates. One in work counts as empty, so a
    /// block that contains itself ends.
    blocks: HashMap<String, Option<BoundingBox3D>>,
}

impl<'a> Boxes<'a> {
    fn new(doc: &'a CadDocument, measure: Option<EntityMeasurer<'a>>) -> Self {
        Self {
            doc,
            measure,
            blocks: HashMap::new(),
        }
    }

    fn measure_text_entity(
        &self,
        entity: &EntityType,
        fallback: impl FnOnce() -> Option<BoundingBox3D>,
    ) -> Option<BoundingBox3D> {
        if let Some(measure) = self.measure {
            match measure(entity) {
                Ok(Some((min, max))) => {
                    return Some(BoundingBox3D::new(
                        Vector3::new(min[0], min[1], min[2]),
                        Vector3::new(max[0], max[1], max[2]),
                    ));
                }
                Ok(None) => return None,
                Err(_) => {}
            }
        }
        fallback()
    }

    fn measure_attribute(&self, a: &AttributeEntity) -> Option<BoundingBox3D> {
        if self.measure.is_some() {
            let entity = EntityType::AttributeEntity(Box::new(a.clone()));
            self.measure_text_entity(&entity, || attribute(a))
        } else {
            attribute(a)
        }
    }

    fn measure_constant_definition(&self, a: &AttributeDefinition) -> Option<BoundingBox3D> {
        if self.measure.is_some() {
            let mut shown = a.clone();
            shown.tag = a.default_value.clone();
            let entity = EntityType::AttributeDefinition(Box::new(shown));
            self.measure_text_entity(&entity, || definition(a, &a.default_value))
        } else {
            definition(a, &a.default_value)
        }
    }

    fn block(&mut self, name: &str) -> Option<BoundingBox3D> {
        let key = name.to_uppercase();
        if let Some(known) = self.blocks.get(&key) {
            return *known;
        }
        self.blocks.insert(key.clone(), None);
        let doc = self.doc;
        let mut all = None;
        for handle in block_objects::members(doc, doc.block_records.get(name)?) {
            let Some(member) = doc.get_entity(Handle::new(handle)) else {
                continue;
            };
            let one = match member {
                EntityType::AttributeDefinition(a) if !a.flags.constant => None,
                EntityType::AttributeDefinition(a) => self.measure_constant_definition(a),
                _ => self.entity(member),
            };
            all = join(all, one);
        }
        self.blocks.insert(key, all);
        all
    }

    fn insert(&mut self, insert: &Insert) -> Option<BoundingBox3D> {
        let drawn = self.block(&insert.block_name).and_then(|b| {
            let record = self.doc.block_records.get(&insert.block_name)?;
            let base = block_objects::base_point(self.doc, record);
            let transform = insert.get_transform();
            let corners: Vec<Vector3> = (0..8)
                .map(|i| {
                    let pick = |bit: i32, lo: f64, hi: f64| if i & bit == 0 { lo } else { hi };
                    let corner = Vector3::new(
                        pick(1, b.min.x, b.max.x),
                        pick(2, b.min.y, b.max.y),
                        pick(4, b.min.z, b.max.z),
                    );
                    transform.apply(corner - base)
                })
                .collect();
            BoundingBox3D::from_points(&corners)
        });
        insert
            .attributes
            .iter()
            .filter(|a| !a.flags.invisible)
            .map(|a| self.measure_attribute(a))
            .fold(drawn, join)
    }

    fn entity(&mut self, entity: &EntityType) -> Option<BoundingBox3D> {
        match entity {
            EntityType::Insert(i) => self.insert(i),
            EntityType::Dimension(d) => self
                .block(&d.base().block_name)
                .or_else(|| Some(entity.as_entity().bounding_box())),
            EntityType::Text(t) => self.measure_text_entity(entity, || text(t)),
            EntityType::MText(t) => self.measure_text_entity(entity, || mtext(t)),
            EntityType::AttributeEntity(a) => self.measure_text_entity(entity, || attribute(a)),
            EntityType::AttributeDefinition(a) => {
                self.measure_text_entity(entity, || definition(a, &a.tag))
            }
            EntityType::Ellipse(e) => ellipse(e),
            EntityType::LwPolyline(p) => {
                Some(from_groups(&entity_to_dxf(entity)).ocs_to_wcs(p.normal))
            }
            EntityType::Polyline2D(p) => Some(from_groups(&old_polyline(p)).ocs_to_wcs(p.normal)),
            // The boundary of a hatch, arcs and ellipse parts tight (the model box is loose).
            EntityType::Wipeout(_) | EntityType::Hatch(_) => Some(from_groups(&entity_to_dxf(entity))),
            EntityType::Ray(_) | EntityType::XLine(_) => None,
            _ => Some(entity.as_entity().bounding_box()),
        }
    }
}

fn join(a: Option<BoundingBox3D>, b: Option<BoundingBox3D>) -> Option<BoundingBox3D> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.merge(&b)),
        (a, b) => a.or(b),
    }
}

fn from_groups(groups: &[(i16, DxfValue)]) -> BoundingBox3D {
    let (min, max) = compute_entity_bbox(groups);
    BoundingBox3D::new(
        Vector3::new(min[0], min[1], min[2]),
        Vector3::new(max[0], max[1], max[2]),
    )
}

/// The groups of the same line as an LWPOLYLINE.
fn old_polyline(p: &Polyline2D) -> Vec<(i16, DxfValue)> {
    let mut groups = vec![
        (0, DxfValue::Str("LWPOLYLINE".into())),
        (70, DxfValue::Int(i64::from(p.is_closed()))),
        (38, DxfValue::Real(p.elevation)),
    ];
    for v in &p.vertices {
        groups.push((10, DxfValue::Point([v.location.x, v.location.y, 0.0])));
        groups.push((42, DxfValue::Real(v.bulge)));
    }
    groups
}

fn ellipse(e: &Ellipse) -> Option<BoundingBox3D> {
    let major = e.major_axis;
    let minor = e.normal.normalize().cross(&major) * e.minor_axis_ratio;
    let at = |t: f64| e.center + major * t.cos() + minor * t.sin();
    let sweep = if e.is_full() {
        TAU
    } else {
        (e.end_parameter - e.start_parameter).rem_euclid(TAU)
    };
    let mut points = vec![at(e.start_parameter), at(e.start_parameter + sweep)];
    for (u, v) in [(major.x, minor.x), (major.y, minor.y), (major.z, minor.z)] {
        let turn = v.atan2(u);
        points.extend(
            [turn, turn + PI]
                .into_iter()
                .filter(|t| (t - e.start_parameter).rem_euclid(TAU) <= sweep)
                .map(at),
        );
    }
    BoundingBox3D::from_points(&points)
}

/// A block of letters with its lower left corner `left`, `down` from `at`, turned around `at`.
struct Letters {
    at: Vector3,
    left: f64,
    down: f64,
    width: f64,
    height: f64,
    rotation: f64,
    normal: Vector3,
    wcs_origin: bool,
}

impl Letters {
    fn corners(&self) -> [[f64; 3]; 4] {
        let (sin, cos) = self.rotation.sin_cos();
        let plane = Matrix3::arbitrary_axis(self.normal);
        [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)].map(|(i, j)| {
            let (x, y) = (i * self.width - self.left, j * self.height - self.down);
            let rx = x * cos - y * sin;
            let ry = x * sin + y * cos;
            let pt = if self.wcs_origin {
                // MTEXT insertion_point is already in WCS; only rotate/extrude local box offsets.
                let offset = plane.transform_point(Vector3::new(rx, ry, 0.0));
                Vector3::new(self.at.x + offset.x, self.at.y + offset.y, self.at.z + offset.z)
            } else {
                plane.transform_point(Vector3::new(self.at.x + rx, self.at.y + ry, self.at.z))
            };
            [pt.x, pt.y, pt.z]
        })
    }

    fn boxed(&self) -> Option<BoundingBox3D> {
        let corners = self
            .corners()
            .map(|[x, y, z]| Vector3::new(x, y, z));
        BoundingBox3D::from_points(&corners)
    }
}

fn line_letters(
    value: &str,
    at: Vector3,
    justified: (Option<Vector3>, i64, i64),
    size: (f64, f64),
    rotation: f64,
    normal: Vector3,
) -> Option<Letters> {
    if value.is_empty() {
        return None;
    }
    let (height, factor) = size;
    let width = value.chars().count() as f64 * LETTER * height * factor;
    let (at, left, down) = match justified {
        // Aligned (3) and fit (5) start at the insertion point.
        (Some(point), h, v) if (h, v) != (0, 0) && h != 3 && h != 5 => {
            let left = match h {
                1 | 4 => width / 2.0,
                2 => width,
                _ => 0.0,
            };
            let down = match v {
                3 => height,
                2 => height / 2.0,
                _ if h == 4 => height / 2.0,
                _ => 0.0,
            };
            (point, left, down)
        }
        _ => (at, 0.0, 0.0),
    };
    Some(Letters {
        at,
        left,
        down,
        width,
        height,
        rotation,
        normal,
        wcs_origin: false,
    })
}

/// A text of one line. `justified` has the alignment point, the horizontal (72) and the vertical
/// (73) alignment.
fn line(
    value: &str,
    at: Vector3,
    justified: (Option<Vector3>, i64, i64),
    size: (f64, f64),
    rotation: f64,
    normal: Vector3,
) -> Option<BoundingBox3D> {
    line_letters(value, at, justified, size, rotation, normal)?.boxed()
}

fn text(t: &Text) -> Option<BoundingBox3D> {
    let justified = (
        t.alignment_point,
        t.horizontal_alignment as i64,
        t.vertical_alignment as i64,
    );
    let size = (t.height, t.width_factor);
    line(
        &t.value,
        t.insertion_point,
        justified,
        size,
        t.rotation,
        t.normal,
    )
}

fn attribute(a: &AttributeEntity) -> Option<BoundingBox3D> {
    if let Some(long) = &a.embedded_mtext {
        return mtext(long);
    }
    let justified = (
        Some(a.alignment_point),
        a.horizontal_alignment.to_value() as i64,
        a.vertical_alignment.to_value() as i64,
    );
    let size = (a.height, a.width_factor);
    line(
        &a.value,
        a.insertion_point,
        justified,
        size,
        a.rotation,
        a.normal,
    )
}

fn definition(a: &AttributeDefinition, shown: &str) -> Option<BoundingBox3D> {
    let justified = (
        Some(a.alignment_point),
        a.horizontal_alignment.to_value() as i64,
        a.vertical_alignment.to_value() as i64,
    );
    let size = (a.height, a.width_factor);
    line(
        shown,
        a.insertion_point,
        justified,
        size,
        a.rotation,
        a.normal,
    )
}

fn mtext_letters(t: &MText) -> Option<Letters> {
    if t.value.is_empty() {
        return None;
    }
    let lines: Vec<usize> = t
        .value
        .split("\\P")
        .map(|line| line.chars().count())
        .collect();
    let longest = lines.iter().copied().max().unwrap_or(0) as f64 * LETTER * t.height;
    let width = if t.rectangle_width > 0.0 {
        t.rectangle_width
    } else if t.extents_width > 0.0 {
        t.extents_width
    } else {
        longest
    };
    let height = if t.extents_height > 0.0 {
        t.extents_height
    } else {
        let pitch = LINE * t.line_spacing_factor * t.height;
        (lines.len() as f64 - 1.0) * pitch + t.height
    };
    let place = t.attachment_point as i64 - 1;
    Some(Letters {
        at: t.insertion_point,
        left: width * (place % 3) as f64 / 2.0,
        down: height * (2 - place / 3) as f64 / 2.0,
        width,
        height,
        rotation: mtext_direction::angle(t),
        normal: t.normal,
        wcs_origin: true,
    })
}

/// The measured size, when the drawing has it; else the width of the column and as many lines
/// as the text has.
fn mtext(t: &MText) -> Option<BoundingBox3D> {
    mtext_letters(t)?.boxed()
}

/// Oriented 3D corner loop `[bl, br, tr, tl]` for a `Text` or `MText` entity,
/// used to render lightweight preview outlines during interactive commands.
pub(crate) fn text_box_corners(ent: &EntityType) -> Option<[[f64; 3]; 4]> {
    match ent {
        EntityType::Text(t) => line_letters(
            &t.value,
            t.insertion_point,
            (
                t.alignment_point,
                t.horizontal_alignment as i64,
                t.vertical_alignment as i64,
            ),
            (t.height, t.width_factor),
            t.rotation,
            t.normal,
        )
        .map(|l| l.corners()),
        EntityType::MText(mt) => mtext_letters(mt).map(|l| l.corners()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::DebugHost;
    use ocs_plugin_api::host::HostApi;

    const TOOLS: &str = r#"
      (defun row (k v) (princ (strcat k "=" (vl-princ-to-string v))) (terpri))
      (defun num (v) (rtos v 2 3))
      (defun arr (a) (apply 'strcat (mapcar '(lambda (v) (strcat (num v) " ")) (vlax-safearray->list a))))
      (defun ext (e / lo hi)
        (if (vl-catch-all-error-p (vl-catch-all-apply 'vla-GetBoundingBox (list (vlax-ename->vla-object e) 'lo 'hi)))
          "none" (strcat (arr lo) "to " (arr hi))))
      (defun box (k e) (row k (ext e)))
      (defun blk (name base ents)
        (entmake (list '(0 . "BLOCK") (cons 2 name) '(70 . 0) (cons 10 base)))
        (foreach e ents (entmake e))
        (entmake '((0 . "ENDBLK"))))
      (defun seg (a b) (list '(0 . "LINE") '(8 . "0") (cons 10 a) (cons 11 b)))
      (defun ref (name pt sx sy ang)
        (list '(0 . "INSERT") '(8 . "0") (cons 2 name) (cons 10 pt) (cons 41 sx) (cons 42 sy) '(43 . 1.0) (cons 50 ang)))
      (defun ins (name pt sx sy ang) (entmake (ref name pt sx sy ang)) (entlast))
      (setq o '(0.0 0.0 0.0))
      (blk "BBA" '(1.0 1.0 0.0) (list (seg '(1.0 1.0 0.0) '(5.0 3.0 0.0))))
    "#;

    fn check(code: &str, expected: &[(&str, &str)]) -> DebugHost {
        let mut host = DebugHost::new(None);
        let ok = super::super::eval_lisp_expr(&format!("{TOOLS}{code}"), &mut host);
        let out = host.captured_output.lock().unwrap().join("|");
        assert!(ok, "{out}");
        // Zeros at the end do not matter.
        let plain = |text: &str| -> Vec<String> {
            text.split_whitespace()
                .map(|w| match w.parse::<f64>() {
                    Ok(v) => format!("{:.3}", v + 0.0),
                    Err(_) => w.to_string(),
                })
                .collect()
        };
        for (name, value) in expected {
            let got = out
                .split(['|', '\n'])
                .find_map(|line| line.trim().strip_prefix(&format!("{name}=")))
                .unwrap_or_else(|| panic!("{name} missing in {out}"));
            assert_eq!(plain(got), plain(value), "{name}");
        }
        host
    }

    #[test]
    fn an_insert_is_measured_by_the_turned_box_of_its_definition() {
        check(
            r#"
            (box "PLAIN" (ins "BBA" '(10.0 20.0 0.0) 1.0 1.0 0.0))
            (box "SCALED" (ins "BBA" '(10.0 20.0 0.0) 2.0 -3.0 0.0))
            (box "TURNED" (ins "BBA" '(10.0 20.0 0.0) 1.0 1.0 (/ pi 6)))
            (blk "BBN" o (list (ref "BBA" '(1.0 0.0 0.0) 1.0 1.0 (/ pi 2))))
            (box "NESTED" (ins "BBN" '(100.0 0.0 0.0) 2.0 2.0 0.0))
            (blk "BB2" o (list (seg o '(1.0 0.0 0.0)) (seg '(9.0 9.0 0.0) '(10.0 10.0 0.0))))
            (box "TWO" (ins "BB2" o 1.0 1.0 (/ pi 4)))
            (blk "BB2N" o (list (ref "BB2" o 1.0 1.0 (/ pi 4))))
            (box "TWONESTED" (ins "BB2N" o 1.0 1.0 (/ pi 4)))
            (blk "BBC" o (list '((0 . "CIRCLE") (8 . "0") (10 0.0 0.0 0.0) (40 . 1.0))))
            (box "CIRCLE" (ins "BBC" o 2.0 1.0 (/ pi 4)))
            (blk "BBARC" o (list (list '(0 . "ARC") '(8 . "0") '(10 0.0 0.0 0.0) '(40 . 1.0) '(50 . 0.0) (cons 51 (/ pi 2)))))
            (box "ARC" (ins "BBARC" o 1.0 1.0 (/ pi 4)))"#,
            &[
                ("PLAIN", "10 20 0 to 14 22 0"),
                ("SCALED", "10 14 0 to 18 20 0"),
                ("TURNED", "9 20 0 to 13.464 23.732 0"),
                ("NESTED", "98 0 0 to 102 8 0"),
                ("TWO", "-7.071 0 0 to 7.071 14.142 0"),
                ("TWONESTED", "-15 -5 0 to 5 15 0"),
                ("CIRCLE", "-2.121 -2.121 0 to 2.121 2.121 0"),
                ("ARC", "-0.707 0 0 to 0.707 1.414 0"),
            ],
        );
    }

    #[test]
    fn what_counts_inside_an_insert() {
        check(
            r#"
            (setq unit (seg o '(1.0 1.0 0.0)))
            (defun one (k name ents) (blk name o ents) (box k (ins name o 1.0 1.0 0.0)))
            (defun att (k v hidden)
              (entmake '((0 . "INSERT") (8 . "0") (66 . 1) (2 . "BBT") (10 0.0 0.0 0.0)))
              (entmake (list '(0 . "ATTRIB") '(8 . "0") '(10 40.0 0.0 0.0) '(40 . 2.0) (cons 1 v) '(2 . "TAG") (cons 70 hidden)))
              (entmake '((0 . "SEQEND") (8 . "0")))
              (box k (entlast)))
            (one "HIDDEN" "BBI" (list unit '((0 . "LINE") (8 . "0") (60 . 1) (10 0.0 0.0 0.0) (11 50.0 50.0 0.0))))
            (one "ATTDEF" "BBT" (list unit '((0 . "ATTDEF") (8 . "0") (10 30.0 0.0 0.0) (40 . 2.0) (1 . "XX") (3 . "p") (2 . "TAG") (70 . 0))))
            (one "CONSTANT" "BBK" (list unit '((0 . "ATTDEF") (8 . "0") (10 30.0 0.0 0.0) (40 . 2.0) (1 . "XX") (3 . "p") (2 . "TAG") (70 . 2))))
            (att "SHOWN" "XX" 0)
            (box "ITSELF" (entnext (entlast)))
            (att "NOTSHOWN" "XX" 1)
            (att "NOTEXT" "" 0)
            (vla-Add (vla-get-Blocks (vla-get-Document (vlax-ename->vla-object (entlast)))) (vlax-3d-point o) "BBE")
            (box "EMPTY" (ins "BBE" o 1.0 1.0 0.0))
            (one "EMPTYINSIDE" "BBMIX" (list unit (ref "BBE" '(80.0 80.0 0.0) 1.0 1.0 0.0)))"#,
            &[
                ("HIDDEN", "0 0 0 to 50 50 0"),
                ("ATTDEF", "0 0 0 to 1 1 0"),
                ("CONSTANT", "0 0 0 to 32.6 2 0"),
                ("SHOWN", "0 0 0 to 42.6 2 0"),
                ("ITSELF", "40 0 0 to 42.6 2 0"),
                ("NOTSHOWN", "0 0 0 to 1 1 0"),
                ("NOTEXT", "0 0 0 to 1 1 0"),
                ("EMPTY", "none"),
                ("EMPTYINSIDE", "0 0 0 to 1 1 0"),
            ],
        );
    }

    #[test]
    fn text_is_measured_around_its_alignment_point() {
        check(
            r#"
            (defun txt (k more) (entmake (append '((0 . "TEXT") (8 . "0") (40 . 2.0) (1 . "XX")) more)) (box k (entlast)))
            (defun mtx (k more) (entmake (append '((0 . "MTEXT") (100 . "AcDbEntity") (8 . "0") (100 . "AcDbMText") (10 50.0 50.0 0.0) (40 . 2.0)) more)) (box k (entlast)))
            (txt "LEFT" '((10 5.0 5.0 0.0)))
            (txt "TURNED" (list '(10 5.0 5.0 0.0) (cons 50 (/ pi 2))))
            (txt "CENTRE" '((10 0.0 0.0 0.0) (11 5.0 5.0 0.0) (72 . 1) (73 . 2)))
            (mtx "COLUMN" '((41 . 30.0) (71 . 1) (1 . "XX")))
            (mtx "MIDDLE" '((41 . 10.0) (71 . 5) (1 . "XX")))
            (mtx "LOWRIGHT" '((41 . 10.0) (71 . 9) (1 . "XX")))"#,
            &[
                ("LEFT", "5 5 0 to 7.6 7 0"),
                ("TURNED", "3 5 0 to 5 7.6 0"),
                ("CENTRE", "3.7 4 0 to 6.3 6 0"),
                ("COLUMN", "50 48 0 to 80 50 0"),
                ("MIDDLE", "45 49 0 to 55 51 0"),
                ("LOWRIGHT", "40 50 0 to 50 52 0"),
            ],
        );
    }

    #[test]
    fn a_bulge_is_measured_tightly() {
        check(
            r#"
            (entmake '((0 . "LWPOLYLINE") (100 . "AcDbEntity") (8 . "0") (100 . "AcDbPolyline") (90 . 2) (70 . 0) (10 0.0 0.0) (42 . 1.0) (10 4.0 0.0)))
            (box "BULGE" (entlast))"#,
            &[("BULGE", "0 -2 0 to 4 0 0")],
        );
    }

    fn near(entity: EntityType, host: &DebugHost, min: [f64; 3], max: [f64; 3]) {
        let got = Boxes::new(host.document(), None).entity(&entity).unwrap();
        let close = |a: Vector3, b: [f64; 3]| {
            let d = a - Vector3::new(b[0], b[1], b[2]);
            d.length() < 1e-3
        };
        assert!(close(got.min, min) && close(got.max, max), "{got:?}");
    }

    #[test]
    fn ellipses_are_measured_tightly() {
        let host = DebugHost::new(None);
        let ellipse = |major: Vector3, end: f64| {
            EntityType::Ellipse(Box::new(Ellipse {
                center: Vector3::new(10.0, 10.0, 0.0),
                major_axis: major,
                minor_axis_ratio: 0.5,
                start_parameter: 0.0,
                end_parameter: end,
                ..Default::default()
            }))
        };
        near(
            ellipse(Vector3::new(2.0, 2.0, 0.0), TAU),
            &host,
            [7.76393, 7.76393, 0.0],
            [12.2361, 12.2361, 0.0],
        );
        near(
            ellipse(Vector3::new(4.0, 0.0, 0.0), PI / 2.0),
            &host,
            [10.0, 10.0, 0.0],
            [14.0, 12.0, 0.0],
        );
    }

    #[test]
    fn a_normal_that_points_down_mirrors_the_box() {
        let host = check("", &[]);
        let down = Vector3::new(0.0, 0.0, -1.0);
        let mut insert = Insert::new("BBA", Vector3::new(10.0, 20.0, 0.0));
        insert.normal = down;
        near(
            EntityType::Insert(Box::new(insert)),
            &host,
            [-14.0, 20.0, 0.0],
            [-10.0, 22.0, 0.0],
        );
        let mut text = Text::new();
        (text.value, text.height, text.normal) = ("XX".into(), 2.0, down);
        text.insertion_point = Vector3::new(5.0, 5.0, 0.0);
        near(
            EntityType::Text(Box::new(text)),
            &host,
            [-7.6, 5.0, 0.0],
            [-5.0, 7.0, 0.0],
        );
    }

    #[test]
    fn the_corners_are_safearrays() {
        check(
            r#"
            (vla-GetBoundingBox (vlax-ename->vla-object (ins "BBA" '(10.0 20.0 0.0) 1.0 1.0 0.0)) 'lo 'hi)
            (row "TYPE" (type lo))
            (row "SHOWN" (vl-prin1-to-string lo))
            (row "LIST" (if (listp lo) "yes" "no"))
            (row "CAR" (if (vl-catch-all-error-p (vl-catch-all-apply 'car (list lo))) "fails" "works"))
            (row "BOUNDS" (strcat (itoa (vlax-safearray-get-l-bound lo 1)) " " (itoa (vlax-safearray-get-u-bound lo 1))))
            (row "ITEM" (num (vlax-safearray-get-element hi 1)))
            (row "OUTSIDE" (if (vl-catch-all-error-p (vl-catch-all-apply 'vlax-safearray-get-element (list hi 3))) "fails" "works"))
            (row "SAME" (if (and (equal lo lo) (eq lo lo)) "yes" "no"))
            (row "VALUE" (num (car (vlax-variant-value (vlax-safearray-value lo)))))
            (vla-Move (vlax-ename->vla-object (entlast)) lo hi)
            (box "MOVED" (entlast))"#,
            &[
                ("TYPE", "safearray"),
                ("SHOWN", "#<safearray...>"),
                ("LIST", "no"),
                ("CAR", "fails"),
                ("BOUNDS", "0 2"),
                ("ITEM", "22"),
                ("OUTSIDE", "fails"),
                ("SAME", "yes"),
                ("VALUE", "10"),
                ("MOVED", "14 22 0 to 18 24 0"),
            ],
        );
    }

    #[test]
    fn a_changed_mtext_forgets_its_measured_size() {
        let mut host = check(
            r#"(entmake '((0 . "MTEXT") (100 . "AcDbEntity") (8 . "0") (100 . "AcDbMText") (10 0.0 0.0 0.0) (40 . 2.0) (41 . 0.0) (71 . 7) (1 . "XX")))"#,
            &[],
        );
        let handle = host
            .document()
            .entities()
            .find(|e| matches!(e, EntityType::MText(_)))
            .unwrap()
            .common()
            .handle;
        let Some(EntityType::MText(t)) = host.document_mut().get_entity_mut(handle) else {
            panic!("no MTEXT");
        };
        (t.extents_width, t.extents_height) = (9.0, 3.0);
        let size = |host: &DebugHost| {
            super::of_handle(host.document(), handle.value())
                .unwrap()
                .unwrap()
                .1
        };
        assert_eq!(size(&host), [9.0, 3.0, 0.0]);
        for (value, expected) in [("XX", [9.0, 3.0, 0.0]), ("XXXX", [5.2, 2.0, 0.0])] {
            let code = format!(
                r#"(setq d (entget (handent "{:X}"))) (entmod (subst (cons 1 "{value}") (assoc 1 d) d))"#,
                handle.value()
            );
            assert!(super::super::eval_lisp_expr(&code, &mut host));
            let got = size(&host);
            assert!(
                got.iter().zip(expected).all(|(a, b)| (a - b).abs() < 1e-9),
                "{value}: {got:?}"
            );
        }
    }

    #[test]
    fn mtext_with_wcs_origin_does_not_extrude_insertion_point() {
        let mut mt = MText::default();
        mt.value = "HI".to_string();
        mt.height = 2.0;
        mt.insertion_point = Vector3::new(100.0, 200.0, 50.0);
        mt.normal = Vector3::new(0.0, 1.0, 0.0);
        // Read from the back of the XZ plane it runs towards -X. This is the angle seen from above.
        mt.rotation = std::f64::consts::PI;
        mt.attachment_point = ocs_plugin_api::host::codec::entities::AttachmentPoint::TopLeft;
        let bb = mtext(&mt).expect("bbox");
        assert!(
            (bb.max.x - 100.0).abs() < 1e-9
                && (bb.max.y - 200.0).abs() < 1e-9
                && (bb.max.z - 50.0).abs() < 1e-9
                && bb.min.x >= 80.0,
            "MTEXT bbox origin should remain at WCS insertion_point, got {bb:?}"
        );
    }

    #[test]
    fn host_measurer_overrides_heuristic_for_text_mtext_and_attributes() {
        let mut doc = CadDocument::new();

        let mut text = Text::new();
        text.value = "IIII".into();
        text.height = 10.0;
        let text_h = doc.add_entity(EntityType::Text(Box::new(text))).unwrap();

        let mut mt = MText::default();
        mt.value = "AB".into();
        mt.height = 5.0;
        let mt_h = doc.add_entity(EntityType::MText(Box::new(mt))).unwrap();

        let mut ins = Insert::new("BLK", Vector3::ZERO);
        let mut attr = AttributeEntity::default();
        attr.common.handle = Handle::new(0x9001);
        attr.value = "TAGVAL".into();
        attr.height = 4.0;
        ins.attributes.push(attr);
        let _ins_h = doc.add_entity(EntityType::Insert(Box::new(ins))).unwrap();

        let exact_text = ([0.5, -0.25, 0.0], [7.25, 10.0, 0.0]);
        let exact_mt = ([1.0, -5.0, 0.0], [8.5, 0.0, 0.0]);
        let exact_attr = ([2.0, 0.0, 0.0], [11.5, 4.0, 0.0]);
        let measure = |ent: &EntityType| -> Result<Option<Corners>, String> {
            match ent {
                EntityType::Text(_) => Ok(Some(exact_text)),
                EntityType::MText(_) => Ok(Some(exact_mt)),
                EntityType::AttributeEntity(_) => Ok(Some(exact_attr)),
                _ => Err("unsupported".into()),
            }
        };

        assert_eq!(
            of_handle_with_measurer(&doc, text_h.value(), Some(&measure)).unwrap().unwrap(),
            exact_text
        );
        assert_eq!(
            of_handle_with_measurer(&doc, mt_h.value(), Some(&measure)).unwrap().unwrap(),
            exact_mt
        );
        assert_eq!(
            of_handle_with_measurer(&doc, 0x9001, Some(&measure)).unwrap().unwrap(),
            exact_attr
        );

        // Host reporting Ok(None) means genuinely no extents (no heuristic fallback).
        let no_extents = |_ent: &EntityType| -> Result<Option<Corners>, String> { Ok(None) };
        assert!(
            of_handle_with_measurer(&doc, text_h.value(), Some(&no_extents))
                .unwrap()
                .is_err()
        );

        // Host reporting Err(_) falls back cleanly to the fixed-width heuristic.
        let unsupported =
            |_ent: &EntityType| -> Result<Option<Corners>, String> { Err("unsupported".into()) };
        let fallback = of_handle_with_measurer(&doc, text_h.value(), Some(&unsupported))
            .unwrap()
            .unwrap();
        assert!((fallback.1[0] - 26.0).abs() < 1e-9, "got {fallback:?}");
    }
}
