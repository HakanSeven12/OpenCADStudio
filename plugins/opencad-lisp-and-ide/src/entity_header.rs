//! The groups every entity list starts with: the entity name (-1), the owner block (330), the
//! `AcDbEntity` marker, paper space (67) and the layout name (410), plus the subclass marker that
//! comes before the entity's own data. Scripts read them (`(cdr (assoc -1 el))`) and filter on
//! them (`(ssget "_X" '((410 . "Model")))`).

use std::collections::HashMap;

use lisp_cad::bridge::DxfValue;
use ocs_plugin_api::host::document::objects::ObjectType;
use ocs_plugin_api::host::{Document as CadDocument, EntityType};

/// Layout names by the handle of the block record that holds the layout's entities.
#[derive(Default)]
pub(super) struct Layouts {
    by_record: HashMap<u64, String>,
    model_record: u64,
}

impl Layouts {
    pub(super) fn of(doc: &CadDocument) -> Self {
        let mut by_record = HashMap::new();
        for object in doc.objects.values() {
            if let ObjectType::Layout(l) = object {
                if !l.block_record.is_null() {
                    by_record.insert(l.block_record.value(), l.name.clone());
                }
            }
        }
        let mut model_record = 0;
        for r in doc.block_records.iter().filter(|r| r.is_layout()) {
            let model = r.name.eq_ignore_ascii_case("*Model_Space");
            if model {
                model_record = r.handle.value();
            }
            by_record.entry(r.handle.value()).or_insert_with(|| {
                if model { "Model".to_string() } else { "Layout1".to_string() }
            });
        }
        Self { by_record, model_record }
    }

    /// Resolve the `(owner_handle, layout_name)` for a single entity without building a full map.
    pub(super) fn place_for_doc(doc: &CadDocument, owner: u64) -> Option<(u64, String)> {
        if owner == 0 {
            let model_h = doc
                .block_records
                .iter()
                .find(|r| r.name.eq_ignore_ascii_case("*Model_Space"))
                .map(|r| r.handle.value())
                .unwrap_or(0);
            return Some((model_h, "Model".to_string()));
        }
        // Fast check against block_records (typically only a handful of entries)
        if let Some(rec) = doc.block_records.iter().find(|r| r.handle.value() == owner) {
            if !rec.is_layout() {
                return None;
            }
            if rec.name.eq_ignore_ascii_case("*Model_Space") {
                return Some((owner, "Model".to_string()));
            }
        }
        for object in doc.objects.values() {
            if let ObjectType::Layout(l) = object {
                if l.block_record.value() == owner {
                    return Some((owner, l.name.clone()));
                }
            }
        }
        if doc
            .block_records
            .iter()
            .any(|r| r.handle.value() == owner && r.is_layout())
        {
            return Some((owner, "Layout1".to_string()));
        }
        None
    }

    /// The owner block and the layout of an entity owned by `owner`. Nothing for an entity
    /// inside a block definition, which has no layout.
    pub(super) fn place(&self, owner: u64) -> Option<(u64, &str)> {
        let owner = if owner == 0 { self.model_record } else { owner };
        match self.by_record.get(&owner) {
            Some(name) => Some((owner, name.as_str())),
            None if owner == self.model_record => Some((owner, "Model")),
            None => None,
        }
    }
}

/// The subclass markers of an entity type, each with the group it stands before (`None` = right
/// after the common groups).
fn subclasses(ent: &EntityType) -> &'static [(&'static str, Option<i16>)] {
    match ent {
        EntityType::Line(_) => &[("AcDbLine", None)],
        EntityType::Circle(_) => &[("AcDbCircle", None)],
        EntityType::Arc(_) => &[("AcDbCircle", None), ("AcDbArc", Some(50))],
        EntityType::Point(_) => &[("AcDbPoint", None)],
        EntityType::LwPolyline(_) => &[("AcDbPolyline", None)],
        EntityType::Text(_) => &[("AcDbText", None), ("AcDbText", Some(73))],
        EntityType::MText(_) => &[("AcDbMText", None)],
        EntityType::Solid(_) => &[("AcDbTrace", None)],
        EntityType::Insert(_) => &[("AcDbBlockReference", None)],
        EntityType::Spline(_) => &[("AcDbSpline", None)],
        EntityType::Ellipse(_) => &[("AcDbEllipse", None)],
        EntityType::Ray(_) => &[("AcDbRay", None)],
        EntityType::XLine(_) => &[("AcDbXline", None)],
        EntityType::Face3D(_) => &[("AcDbFace", None)],
        EntityType::Leader(_) => &[("AcDbLeader", None)],
        EntityType::MultiLeader(_) => &[("AcDbMLeader", None)],
        EntityType::Tolerance(_) => &[("AcDbFcf", None)],
        EntityType::Polyline2D(_) => &[("AcDb2dPolyline", None)],
        EntityType::Polyline3D(_) => &[("AcDb3dPolyline", None)],
        EntityType::Wipeout(_) => &[("AcDbWipeout", None)],
        EntityType::Viewport(_) => &[("AcDbViewport", None)],
        EntityType::Table(_) => &[("AcDbBlockReference", None)],
        _ => &[],
    }
}

/// Groups that every entity shares; the subclass marker comes after them.
fn is_common(code: i16) -> bool {
    matches!(code, -1 | 0 | 5 | 330 | 100 | 67 | 410 | 8 | 6 | 62 | 370 | 48 | 60 | 420 | 430 | 440 | 347 | 390 | 284)
}

/// The paper-space (67) and layout (410) groups `add` gives `ent`, without building its list.
pub(super) fn space_groups(ent: &EntityType, layouts: &Layouts) -> Vec<(i16, DxfValue)> {
    let mut out = Vec::new();
    if let Some((_, layout)) = layouts.place(ent.common().owner_handle.value()) {
        out.push((
            67,
            DxfValue::Int(if layout.eq_ignore_ascii_case("Model") {
                0
            } else {
                1
            }),
        ));
        out.push((410, DxfValue::Str(layout.to_string())));
    }
    out
}

/// Adds the header groups to `list` for a single entity without building a full `Layouts` map.
pub(super) fn add_for_doc(list: &mut Vec<(i16, DxfValue)>, ent: &EntityType, doc: &CadDocument) {
    let place = Layouts::place_for_doc(doc, ent.common().owner_handle.value());
    add_with_place(list, ent, place.as_ref().map(|(o, n)| (*o, n.as_str())));
}

/// Adds the header groups to `list`, the entity list of `ent` read by `entity_to_dxf`.
pub(super) fn add(list: &mut Vec<(i16, DxfValue)>, ent: &EntityType, layouts: &Layouts) {
    let place = layouts.place(ent.common().owner_handle.value());
    add_with_place(list, ent, place);
}

fn add_with_place(
    list: &mut Vec<(i16, DxfValue)>,
    ent: &EntityType,
    place: Option<(u64, &str)>,
) {
    let handle = ent.common().handle.value();
    let has = |list: &Vec<(i16, DxfValue)>, code: i16| list.iter().any(|(c, _)| *c == code);
    let had_subclass = has(list, 100);

    if !has(list, -1) {
        list.insert(0, (-1, DxfValue::Handle(handle)));
    }
    let after = |list: &Vec<(i16, DxfValue)>, code: i16| {
        list.iter().position(|(c, _)| *c == code).map_or(list.len(), |i| i + 1)
    };
    if !has(list, 330) {
        let owner = place.map(|(o, _)| o).unwrap_or(ent.common().owner_handle.value());
        if owner != 0 {
            let at = after(list, 0);
            list.insert(at, (330, DxfValue::Handle(owner)));
        }
    }
    let mut at = after(list, 5);
    let mut header = vec![(100, DxfValue::Str("AcDbEntity".into()))];
    if let Some((_, layout)) = place {
        if !layout.eq_ignore_ascii_case("Model") {
            header.push((67, DxfValue::Int(1)));
        } else {
            header.push((67, DxfValue::Int(0)));
        }
        header.push((410, DxfValue::Str(layout.to_string())));
    }
    for g in header {
        if !list.iter().any(|(c, v)| *c == g.0 && (g.0 != 100 || *v == g.1)) {
            list.insert(at, g);
            at += 1;
        }
    }

    if had_subclass {
        return;
    }
    for (name, before) in subclasses(ent) {
        let marker = (100, DxfValue::Str((*name).into()));
        let at = match before {
            None => list.iter().position(|(c, _)| !is_common(*c)).unwrap_or(list.len()),
            Some(code) => match list.iter().position(|(c, _)| c == code) {
                Some(i) => i,
                None => continue,
            },
        };
        list.insert(at, marker);
    }
}

#[cfg(test)]
mod tests {
    fn run(code: &str) -> String {
        let mut host = crate::context::DebugHost::new(None);
        let ok = super::super::eval_lisp_expr(code, &mut host);
        let out = host.captured_output.lock().unwrap().join("|");
        assert!(ok, "{out}");
        out
    }

    /// The group order the reference gives for these entities.
    #[test]
    fn entget_starts_with_name_owner_and_layout() {
        let out = run(r#"
          (defun codes (e) (mapcar 'car (vl-remove-if '(lambda (p) (= 62 (car p))) (entget e))))
          (entmake '((0 . "LINE") (10 0 0 0) (11 1 1 0)))
          (setq e (entlast) el (entget e))
          (princ (strcat "\nLINE=" (vl-prin1-to-string (codes e))))
          (princ (strcat "\nNAME=" (vl-prin1-to-string (eq e (cdr (assoc -1 el))))))
          (princ (strcat "\nHEAD=" (vl-prin1-to-string (list (cdr (assoc 67 el)) (cdr (assoc 410 el)) (cdr (assoc 100 el))))))
          (entmake '((0 . "ARC") (10 0 0 0) (40 . 1) (50 . 0) (51 . 1)))
          (princ (strcat "\nARC=" (vl-prin1-to-string (codes (entlast)))))
          (princ (strcat "\nMODEL=" (itoa (sslength (ssget "_X" '((410 . "Model")))))))
          (princ (strcat "\nSUBCLASS=" (itoa (sslength (ssget "_X" '((100 . "AcDbCircle")))))))
          (princ (strcat "\nAPPLY=" (vl-prin1-to-string (null (entmod (subst '(8 . "L2") (assoc 8 el) el))))))
          (princ (strcat "\nLAYER=" (cdr (assoc 8 (entget e)))))
        "#);
        for want in [
            "LINE=(-1 0 330 5 100 67 410 8 100 10 11 210)",
            "NAME=T",
            "HEAD=(0 \"Model\" \"AcDbEntity\")",
            "ARC=(-1 0 330 5 100 67 410 8 100 10 40 210 100 50 51)",
            "MODEL=2",
            "SUBCLASS=2",
            "APPLY=nil",
            "LAYER=L2",
        ] {
            assert!(out.contains(want), "missing {want}: {out}");
        }
    }
}
