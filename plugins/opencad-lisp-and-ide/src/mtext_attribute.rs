//! Attributes of several lines (ATTDEF and ATTRIB) in `entget` / `entmake` / `entmod`.
//!
//! Such an attribute carries a second text, an MTEXT. Its groups follow the ones of the
//! attribute after `(101 . "Embedded Object")`, so 1, 10, 11, 40, 41, 71, 72 come twice. Just
//! before it a second 71 says that the attribute has several lines (4 for a definition, 2 for an
//! attribute, 0 for one line). Position, height, rotation, style and justification belong to
//! the attribute and the MTEXT follows them; the text, the width and the mask are its own.

use super::{dxf_to_f64, dxf_to_i64, mtext_mask};
use lisp_cad::bridge::DxfValue;
use ocs_plugin_api::host::codec::entities::{
    AttributeDefinition, AttributeEntity, HorizontalAlignment, MText, MTextFlag, VerticalAlignment,
};
use ocs_plugin_api::host::codec::types::Vector3;

type Records = Vec<(i16, DxfValue)>;

/// The fields a definition and an attribute have in common.
pub(super) struct Fields<'a> {
    value: &'a mut String,
    first_value: &'a mut Option<String>,
    text: &'a mut Option<Box<MText>>,
    flag: &'a mut MTextFlag,
    on: MTextFlag,
    is_multiline: &'a mut bool,
    line_count: &'a mut i16,
    insertion: Vector3,
    alignment: &'a mut Vector3,
    horizontal: HorizontalAlignment,
    vertical: &'a mut VerticalAlignment,
    height: f64,
    rotation: f64,
    style: &'a str,
    normal: Vector3,
}

macro_rules! fields {
    ($a:expr, $value:ident, $on:ident) => {
        Fields {
            value: &mut $a.$value,
            first_value: &mut $a.single_line_value,
            text: &mut $a.embedded_mtext,
            flag: &mut $a.mtext_flag,
            on: MTextFlag::$on,
            is_multiline: &mut $a.is_multiline,
            line_count: &mut $a.line_count,
            insertion: $a.insertion_point,
            alignment: &mut $a.alignment_point,
            horizontal: $a.horizontal_alignment,
            vertical: &mut $a.vertical_alignment,
            height: $a.height,
            rotation: $a.rotation,
            style: &$a.text_style,
            normal: $a.normal,
        }
    };
}

impl<'a> From<&'a mut AttributeDefinition> for Fields<'a> {
    fn from(a: &'a mut AttributeDefinition) -> Self {
        fields!(a, default_value, ConstantMultiLine)
    }
}

impl<'a> From<&'a mut AttributeEntity> for Fields<'a> {
    fn from(a: &'a mut AttributeEntity) -> Self {
        fields!(a, value, MultiLine)
    }
}

/// What the MTEXT takes over from its attribute.
#[derive(Clone, PartialEq)]
struct Placement {
    point: Vector3,
    attachment: i16,
    height: f64,
    rotation: f64,
    style: String,
    normal: Vector3,
}

impl Fields<'_> {
    fn placement(&self) -> Placement {
        let justified = self.horizontal != HorizontalAlignment::Left
            || *self.vertical != VerticalAlignment::Baseline;
        let (column, middle) = match self.horizontal {
            HorizontalAlignment::Center => (2, false),
            HorizontalAlignment::Right => (3, false),
            HorizontalAlignment::Middle => (2, true),
            _ => (1, false),
        };
        let row = match *self.vertical {
            _ if middle => 3,
            VerticalAlignment::Middle => 3,
            VerticalAlignment::Bottom => 6,
            _ => 0,
        };
        Placement {
            point: if justified {
                *self.alignment
            } else {
                self.insertion
            },
            attachment: row + column,
            height: self.height,
            rotation: self.rotation,
            style: self.style.to_string(),
            normal: self.normal,
        }
    }
}

/// An `entmake` / `entmod` list in its two parts.
pub(super) struct Parts {
    /// The groups of the attribute, each alignment group once.
    pub(super) own: Records,
    /// The groups after 101, when the list has them.
    text: Option<Records>,
    /// The first group 1 of a list that has both texts.
    first_value: Option<String>,
    off: bool,
    before: Option<Placement>,
}

/// Splits `elist`, which is about to change (or make) the attribute `a`.
pub(super) fn split<'a>(a: impl Into<Fields<'a>>, elist: &[(i16, DxfValue)]) -> Parts {
    let a = a.into();
    let marker = elist.iter().position(|(code, _)| *code == 101);
    let several = marker.is_some() || a.text.is_some();
    let mut parts = Parts {
        own: Vec::new(),
        text: marker.map(|at| elist[at + 1..].to_vec()),
        first_value: None,
        off: false,
        before: a.text.is_some().then(|| a.placement()),
    };
    if !several {
        parts.own = elist.to_vec();
        return parts;
    }
    let old = [a.alignment.x, a.alignment.y, a.alignment.z];
    let (mut tag, mut generation, mut horizontal) = (false, false, false);
    let mut alignment: Option<[f64; 3]> = None;
    for (code, val) in &elist[..marker.unwrap_or(elist.len())] {
        match (*code, val) {
            (1, DxfValue::Str(s)) if marker.is_some() => {
                parts.first_value = Some(s.clone());
                continue;
            }
            (2, _) => tag = true,
            (71, v) if tag || generation => {
                parts.off = dxf_to_i64(v) == Some(0);
                continue;
            }
            (71, _) => generation = true,
            // 72 and 11 are there twice: the first 72 counts, and the 11 that was changed.
            (72, _) if horizontal => continue,
            (72, _) => horizontal = true,
            (11, DxfValue::Point(p)) => {
                if alignment.is_none_or(|chosen| chosen == old || a.text.is_none()) {
                    alignment = Some(*p);
                }
                continue;
            }
            _ => {}
        }
        parts.own.push((*code, val.clone()));
    }
    parts
        .own
        .extend(alignment.map(|p| (11, DxfValue::Point(p))));
    parts
}

/// Brings the MTEXT of `a` in line after `parts.own` went into the attribute.
pub(super) fn finish<'a>(a: impl Into<Fields<'a>>, parts: &Parts) {
    let a = a.into();
    if parts.off {
        if a.text.take().is_some() {
            *a.value = a.value.replace("\\P", " ");
        }
        *a.first_value = None;
        *a.flag = MTextFlag::SingleLine;
        *a.is_multiline = false;
        *a.line_count = 1;
        return;
    }
    if a.text.is_none() {
        if parts.text.is_none() {
            return;
        }
        // Several lines hang from their point; text on a baseline stands on it.
        if *a.vertical == VerticalAlignment::Baseline && a.horizontal != HorizontalAlignment::Middle
        {
            if a.horizontal == HorizontalAlignment::Left {
                *a.alignment = a.insertion;
            }
            *a.vertical = VerticalAlignment::Top;
        }
    }
    let now = a.placement();
    let text = a.text.get_or_insert_with(|| Box::new(MText::new()));
    let before = parts.before.as_ref();
    let mut resized = false;
    if before.map(|b| b.point) != Some(now.point) {
        text.insertion_point = now.point;
    }
    if before.map(|b| b.attachment) != Some(now.attachment) {
        text.attachment_point = now.attachment.into();
    }
    if before.map(|b| b.height) != Some(now.height) {
        text.height = now.height;
        resized = true;
    }
    if before.map(|b| b.rotation) != Some(now.rotation) {
        text.rotation = now.rotation;
        text.dwg_x_direction = None;
    }
    if before.map(|b| &b.style) != Some(&now.style) {
        text.style = now.style;
        resized = true;
    }
    if before.map(|b| b.normal) != Some(now.normal) {
        text.normal = now.normal;
        text.dwg_x_direction = None;
    }

    let groups = parts.text.as_deref();
    // A list with one text gives it to both; a list with both texts has the long one last.
    let content = match groups {
        Some(groups) => groups.iter().rev().find_map(|(code, val)| match val {
            DxfValue::Str(s) if *code == 1 => Some(s),
            _ => None,
        }),
        None => parts
            .own
            .iter()
            .any(|(code, _)| *code == 1)
            .then_some(&*a.value),
    };
    if let Some(content) = content {
        let content = content.replace("\r\n", "\\P").replace(['\n', '\r'], "\\P");
        if groups.is_none() {
            *a.first_value = Some(content.clone());
        }
        resized |= text.value != content;
        text.value = content;
    }
    if let Some(first) = &parts.first_value {
        *a.first_value = Some(first.clone());
    }
    if let Some(groups) = groups {
        mtext_mask::apply(text, groups);
        let real = |wanted: i16| {
            groups
                .iter()
                .find(|(code, _)| *code == wanted)
                .and_then(|(_, val)| dxf_to_f64(val))
        };
        if let Some(width) = real(41).filter(|w| w.is_finite() && *w >= 0.0) {
            resized |= text.rectangle_width != width;
            text.rectangle_width = width;
        }
        if let Some(spacing) = real(44).filter(|s| s.is_finite() && *s > 0.0) {
            resized |= text.line_spacing_factor != spacing;
            text.line_spacing_factor = spacing;
        }
    }
    if resized {
        text.extents_width = 0.0;
        text.extents_height = 0.0;
    }
    a.value.clone_from(&text.value);
    *a.flag = a.on;
    *a.is_multiline = true;
    *a.line_count = text.value.matches("\\P").count() as i16 + 1;
}

/// Group 1 of the attribute itself: with several lines the text is in the part after 101.
pub(super) fn own_value(
    value: &str,
    first: &Option<String>,
    text: &Option<Box<MText>>,
) -> DxfValue {
    DxfValue::Str(if text.is_some() {
        first.clone().unwrap_or_default()
    } else {
        value.to_string()
    })
}

/// The groups from the second 71 on; nothing for an attribute of one line.
pub(super) fn push_groups(
    list: &mut Records,
    text: &Option<Box<MText>>,
    on: MTextFlag,
    horizontal: HorizontalAlignment,
    alignment: Vector3,
) {
    let Some(text) = text else { return };
    let point = |p: Vector3| DxfValue::Point([p.x, p.y, p.z]);
    let (sin, cos) = text.rotation.sin_cos();
    list.extend([
        (71, DxfValue::Int(on as i64)),
        (72, DxfValue::Int(horizontal.to_value() as i64)),
        (11, point(alignment)),
        (101, DxfValue::Str("Embedded Object".into())),
        (10, point(text.insertion_point)),
        (40, DxfValue::Real(text.height)),
        (41, DxfValue::Real(text.rectangle_width)),
        (71, DxfValue::Int(text.attachment_point as i64)),
        (72, DxfValue::Int(text.drawing_direction as i64)),
        (1, DxfValue::Str(text.value.clone())),
        (7, DxfValue::Str(text.style.clone())),
        (210, point(text.normal)),
        (11, DxfValue::Point([cos, sin, 0.0])),
        (42, DxfValue::Real(text.extents_width)),
        (43, DxfValue::Real(text.extents_height)),
        (
            50,
            DxfValue::Real(text.rotation.rem_euclid(std::f64::consts::TAU)),
        ),
        (73, DxfValue::Int(text.line_spacing_style as i64)),
        (44, DxfValue::Real(text.line_spacing_factor)),
    ]);
    mtext_mask::push_groups(text, list);
}

#[cfg(test)]
mod tests {
    use super::*;
    use ocs_plugin_api::host::codec::entities::{AttachmentPoint, Insert};
    use ocs_plugin_api::host::codec::types::Handle;
    use ocs_plugin_api::host::codec::EntityType;
    use ocs_plugin_api::host::HostApi;

    const HELPERS: &str = r#"
      (defun show (k v) (princ (strcat k "=" (vl-prin1-to-string v))) (terpri))
      (defun long (e) (cdr (member (assoc 101 (entget e)) (entget e))))
      (setq made '((0 . "ATTDEF") (8 . "0") (10 5.0 6.0 0.0) (40 . 2.5) (1 . "") (72 . 0) (11 5.0 6.0 0.0)
                   (3 . "Note") (2 . "NOTE") (70 . 0) (73 . 0) (74 . 3) (280 . 0) (71 . 4) (72 . 0) (11 5.0 6.0 0.0)
                   (101 . "Embedded Object") (10 5.0 6.0 0.0) (40 . 2.5) (41 . 30.0) (71 . 1) (72 . 5) (1 . "One\\PTwo")))
    "#;

    fn run(host: &mut crate::context::DebugHost, code: &str) -> String {
        let ok = super::super::eval_lisp_expr(&format!("{HELPERS}{code}"), host);
        let out = host.captured_output.lock().unwrap().join("|");
        assert!(ok, "{out}");
        out
    }

    fn definition(host: &crate::context::DebugHost) -> AttributeDefinition {
        let found = host.document().entities().find_map(|e| match e {
            EntityType::AttributeDefinition(a) => Some(a.clone()),
            _ => None,
        });
        found.expect("no ATTDEF")
    }

    #[test]
    fn a_definition_is_made_and_read_back() {
        let mut host = crate::context::DebugHost::new(None);
        let out = run(
            &mut host,
            r#"
          (setq e (entmakex made) g (entget e))
          (show "OWN" (list (cdr (assoc 1 g)) (cdr (assoc 41 g)) (cdr (assoc 71 g)) (cdr (assoc 74 g))))
          (show "LONG" (mapcar '(lambda (c) (cdr (assoc c (long e)))) '(1 40 41 71)))
        "#,
        );
        assert!(out.contains(r#"OWN=("" 1.0 0 3)"#), "{out}");
        assert!(out.contains(r#"LONG=("One\\PTwo" 2.5 30.0 1)"#), "{out}");
        let a = definition(&host);
        assert_eq!(a.default_value, "One\\PTwo");
        assert_eq!(
            (a.mtext_flag, a.is_multiline, a.line_count),
            (MTextFlag::ConstantMultiLine, true, 2)
        );
        assert_eq!((a.text_generation_flags, a.width_factor), (0, 1.0));
        let text = a.embedded_mtext.unwrap();
        assert_eq!(
            (text.value.as_str(), text.rectangle_width),
            ("One\\PTwo", 30.0)
        );
        assert_eq!(text.insertion_point, Vector3::new(5.0, 6.0, 0.0));
    }

    #[test]
    fn entmod_of_the_attribute_takes_the_text_along() {
        let mut host = crate::context::DebugHost::new(None);
        let out = run(
            &mut host,
            r#"
          (setq e (entmakex made))
          (defun swap (c v) (entmod (subst (cons c v) (assoc c (entget e)) (entget e))))
          (swap 1 "only the first")
          (show "FIRST" (list (cdr (assoc 1 (entget e))) (cdr (assoc 1 (long e)))))
          (swap 40 5.0) (swap 50 0.5) (swap 72 1) (swap 74 1) (swap 11 '(50.0 60.0 0.0))
          (setq on nil)
          (entmod (mapcar '(lambda (x) (if (= (car x) 101) (setq on T))
                             (if (and on (= (car x) 41)) '(41 . 12.0) x)) (entget e)))
          (show "GROUPS" (mapcar '(lambda (c) (cdr (assoc c (long e)))) '(10 40 41 50 71)))
          (entmod (list (cons -1 e) '(1 . "A\\PB\\PC")))
          (show "SHORT" (list (cdr (assoc 1 (entget e))) (cdr (assoc 1 (long e)))))
        "#,
        );
        assert!(
            out.contains(r#"FIRST=("only the first" "One\\PTwo")"#),
            "{out}"
        );
        assert!(
            out.contains("GROUPS=((50.0 60.0 0.0) 5.0 12.0 0.5 8)"),
            "{out}"
        );
        assert!(out.contains(r#"SHORT=("A\\PB\\PC" "A\\PB\\PC")"#), "{out}");
        let a = definition(&host);
        assert_eq!((a.line_count, a.width_factor), (3, 1.0));
        assert_eq!(
            a.embedded_mtext.unwrap().attachment_point,
            AttachmentPoint::BottomCenter
        );
    }

    #[test]
    fn activex_turns_several_lines_on_and_off() {
        let mut host = crate::context::DebugHost::new(None);
        let out = run(
            &mut host,
            r#"
          (setq e (entmakex '((0 . "ATTDEF") (8 . "0") (10 1.0 2.0 0.0) (40 . 2.5) (1 . "One") (2 . "T") (3 . "P") (70 . 0)))
                o (vlax-ename->vla-object e))
          (show "BEFORE" (list (vla-get-MTextAttribute o) (vl-catch-all-error-p (vl-catch-all-apply 'vla-put-MTextBoundaryWidth (list o 9.0)))))
          (vla-put-MTextAttribute o :vlax-true)
          (vla-put-MTextBoundaryWidth o 40.0)
          (vla-put-TextString o "First\\PSecond")
          (vla-put-LockPosition o :vlax-true)
          (show "ON" (list (vla-get-MTextAttribute o) (vla-get-MTextBoundaryWidth o) (vla-get-TextString o)
                           (vla-get-LockPosition o) (vla-get-InsertionPoint o)))
          (vla-Move o '(0.0 0.0 0.0) '(10.0 0.0 0.0))
          (vla-ScaleEntity o '(11.0 2.0 0.0) 2.0)
          (show "MOVED" (mapcar '(lambda (c) (cdr (assoc c (long e)))) '(10 40 41)))
          (vla-put-InsertionPoint o '(7.0 8.0 0.0))
          (show "PUT" (list (cdr (assoc 10 (long e))) (cdr (assoc 11 (entget e)))))
        "#,
        );
        assert!(out.contains("BEFORE=(:vlax-false T)"), "{out}");
        assert!(
            out.contains(r#"ON=(:vlax-true 40.0 "First\\PSecond" :vlax-true (1.0 2.0 0.0))"#),
            "{out}"
        );
        assert!(out.contains("MOVED=((11.0 2.0 0.0) 5.0 80.0)"), "{out}");
        assert!(out.contains("PUT=((7.0 8.0 0.0) (7.0 8.0 0.0))"), "{out}");
        let out = run(
            &mut host,
            r#"(setq e (entlast) o (vlax-ename->vla-object e))
               (vla-put-MTextAttribute o :vlax-false)
               (show "OFF" (list (vla-get-MTextAttribute o) (vla-get-TextString o) (assoc 101 (entget e))))"#,
        );
        assert!(
            out.contains(r#"OFF=(:vlax-false "First Second" nil)"#),
            "{out}"
        );
        let a = definition(&host);
        assert!(a.embedded_mtext.is_none() && !a.is_multiline);
        assert_eq!(
            (a.mtext_flag, a.text_generation_flags),
            (MTextFlag::SingleLine, 0)
        );
    }

    #[test]
    fn the_attribute_of_an_insert_shows_the_new_text() {
        let mut host = crate::context::DebugHost::new(None);
        let mut a = AttributeEntity::new("NOTE".to_string(), "One\\PTwo".to_string());
        a.common.handle = Handle::new(0x7001);
        a.height = 2.5;
        a.vertical_alignment = VerticalAlignment::Top;
        a.mtext_flag = MTextFlag::MultiLine;
        a.is_multiline = true;
        let mut text = MText::new();
        text.value = a.value.clone();
        text.rectangle_width = 30.0;
        a.embedded_mtext = Some(Box::new(text));
        let mut ins = Insert::new("FXB", Vector3::new(1.0, 2.0, 0.0));
        ins.attributes.push(a);
        host.add_entity(EntityType::Insert(ins));
        let out = run(
            &mut host,
            r#"
          (setq e (entnext (entnext)) o (vlax-ename->vla-object e))
          (show "GET" (list (vla-get-TextString o) (vla-get-MTextAttribute o) (vla-get-MTextBoundaryWidth o)))
          (vla-put-TextString o "New\nText")
          (vla-put-MTextBoundaryWidth o 15.0)
          (show "SET" (list (vla-get-TextString o) (cdr (assoc 41 (long e))) (cdr (assoc 41 (entget e)))))
        "#,
        );
        assert!(
            out.contains(r#"GET=("One\\PTwo" :vlax-true 30.0)"#),
            "{out}"
        );
        assert!(out.contains(r#"SET=("New\\PText" 15.0 1.0)"#), "{out}");
        let found = host.document().entities().find_map(|e| match e {
            EntityType::Insert(ins) => ins.attributes.first().cloned(),
            _ => None,
        });
        let a = found.unwrap();
        assert_eq!(
            (a.value.as_str(), a.mtext_flag),
            ("New\\PText", MTextFlag::MultiLine)
        );
        let text = a.embedded_mtext.unwrap();
        assert_eq!(
            (text.value.as_str(), text.rectangle_width),
            ("New\\PText", 15.0)
        );
    }
}
