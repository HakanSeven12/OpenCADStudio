use document::entities::{Text, TextHorizontalAlignment as HA, TextVerticalAlignment as VA};

use crate::entities::common::{
    edit_angle_prop as edit_angle, edit_factor_prop as edit_factor, num_prop as num_row,
    parse_prop, ro_prop as ro, square_grip, PropKind,
};
use crate::entities::single_line::{LineSpec, PlacedLine};
use crate::entities::text_support::resolve_text_style;
use crate::entities::traits::{Grippable, PropertyEditable, RenderConvertible, Transformable};
use crate::entities::transform::EntityTransform;
use crate::display::render_entity::{RenderEntity, RenderObject};
use crate::entities::object::{GripApply, GripDef, PropSection, PropValue, Property};
use crate::display::wire_model::SnapHint;
use crate::t;

/// Combined single-line-text justification (horizontal × vertical) shown as one
/// dropdown value. Horizontal-only modes (Aligned/Middle/Fit) ignore the
/// vertical component the way the underlying alignment does.
fn text_justify_str(h: &HA, v: &VA) -> &'static str {
    match (h, v) {
        (HA::Aligned, _) => "Aligned",
        (HA::Fit, _) => "Fit",
        (HA::Middle, _) => "Middle",
        (HA::Left, VA::Baseline) => "Left",
        (HA::Center, VA::Baseline) => "Center",
        (HA::Right, VA::Baseline) => "Right",
        (HA::Left, VA::Top) => "Top left",
        (HA::Center, VA::Top) => "Top center",
        (HA::Right, VA::Top) => "Top right",
        (HA::Left, VA::Middle) => "Middle left",
        (HA::Center, VA::Middle) => "Middle center",
        (HA::Right, VA::Middle) => "Middle right",
        (HA::Left, VA::Bottom) => "Bottom left",
        (HA::Center, VA::Bottom) => "Bottom center",
        (HA::Right, VA::Bottom) => "Bottom right",
    }
}

pub fn sync_text_alignment_point(t: &mut Text) {
    let needs_alignment_point = !matches!(
        (t.horizontal_alignment, t.vertical_alignment),
        (HA::Left, VA::Baseline)
    );
    if needs_alignment_point {
        if matches!(t.horizontal_alignment, HA::Aligned | HA::Fit) {
            let point = t.alignment_point.unwrap_or(t.insertion_point);
            let dx = point.x - t.insertion_point.x;
            let dy = point.y - t.insertion_point.y;
            if dx.hypot(dy) <= 1.0e-9 {
                let span = t.height.max(1.0e-6)
                    * t.width_factor.abs().max(0.01)
                    * t.value.chars().count().max(1) as f64
                    * 0.6;
                t.alignment_point = Some(document::types::Vector3::new(
                    t.insertion_point.x + t.rotation.cos() * span,
                    t.insertion_point.y + t.rotation.sin() * span,
                    t.insertion_point.z,
                ));
            } else {
                t.alignment_point = Some(point);
            }
        } else if t.alignment_point.is_none() {
            t.alignment_point = Some(t.insertion_point);
        }
    } else {
        t.alignment_point = None;
    }
}

fn two_point_span(t: &Text) -> Option<(f64, f64)> {
    if !matches!(t.horizontal_alignment, HA::Aligned | HA::Fit) {
        return None;
    }
    let point = t.alignment_point?;
    let dx = point.x - t.insertion_point.x;
    let dy = point.y - t.insertion_point.y;
    let distance = dx.hypot(dy);
    (distance > 1.0e-9).then(|| (distance, dy.atan2(dx)))
}

fn displayed_rotation(t: &Text) -> f64 {
    two_point_span(t).map_or(t.rotation, |(_, angle)| angle)
}

pub fn to_render_at_scale(
    t: &Text,
    document: &document::Document,
    annotation_scale: f32,
) -> RenderEntity {
    let placed = text_run_placement_at_scale(t, document, annotation_scale);
    let at = t.insertion_point;
    let (x, y, z) = crate::entities::transform::ocs_point_to_wcs(
        (at.x, at.y, at.z),
        (t.normal.x, t.normal.y, t.normal.z),
    );
    RenderEntity {
        pick_tris: Vec::new(),
        object: RenderObject::Text(placed.strokes(t.normal, at.z)),
        snap_pts: vec![(glam::DVec3::new(x, y, z), SnapHint::Insertion)],
        tangent_geoms: vec![],
        key_vertices: vec![],
        fill_tris: vec![],
    }
}

/// What a TEXT says of its line.
pub fn text_line(t: &Text) -> LineSpec<'_> {
    LineSpec {
        value: &t.value,
        insertion: t.insertion_point,
        alignment: t.alignment_point.unwrap_or(t.insertion_point),
        height: t.height,
        rotation: t.rotation,
        width_factor: t.width_factor,
        oblique: t.oblique_angle,
        flags: t.generation_flags,
        justification: [t.horizontal_alignment as i16, t.vertical_alignment as i16],
    }
}

/// Lays a TEXT out where its justification puts it.
pub fn text_run_placement_at_scale(
    t: &Text,
    document: &document::Document,
    annotation_scale: f32,
) -> PlacedLine {
    let scale = if annotation_scale.is_finite() && annotation_scale > 1.0e-9 {
        annotation_scale
    } else {
        1.0
    };
    text_line(t).place(&resolve_text_style(&t.style, document), scale)
}

fn grips(t: &Text) -> Vec<GripDef> {
    let insertion = glam::DVec3::new(
        t.insertion_point.x,
        t.insertion_point.y,
        t.insertion_point.z,
    );
    let alignment = t
        .alignment_point
        .map(|point| square_grip(1, glam::DVec3::new(point.x, point.y, point.z)));
    // A justified text (not Left, Align or Fit) has one grip, at the point
    // its justification puts on it; the insertion point is then only the
    // computed start of the baseline, which an edit recomputes.
    let is_plain_left =
        matches!(t.horizontal_alignment, HA::Left) && matches!(t.vertical_alignment, VA::Baseline);
    let is_two_point = matches!(t.horizontal_alignment, HA::Aligned | HA::Fit);
    match alignment {
        Some(grip) if !is_plain_left && !is_two_point => vec![grip],
        alignment => std::iter::once(square_grip(0, insertion))
            .chain(alignment)
            .collect(),
    }
}

/// The placement point the Properties palette shows as Position. Text
/// alignment is exposed separately as calculated coordinates; for aligned
/// and fit text Position is the first endpoint, for every other non-left
/// mode the alignment anchor that actually places the glyph run.
pub fn position(t: &Text) -> document::types::Vector3 {
    let is_plain_left =
        matches!(t.horizontal_alignment, HA::Left) && matches!(t.vertical_alignment, VA::Baseline);
    let is_two_point = matches!(t.horizontal_alignment, HA::Aligned | HA::Fit);
    if !is_plain_left && !is_two_point {
        t.alignment_point.unwrap_or(t.insertion_point)
    } else {
        t.insertion_point
    }
}

fn properties(t: &Text, text_style_names: &[String]) -> Vec<PropSection> {
    // Which geometry rows are live depends on justification. Plain Left text is
    // anchored by the insertion point and has no second alignment point; every
    // other justification anchors on the alignment point (and recomputes the
    // insertion point), except Aligned/Fit which are true two-point spans where
    // both points are live.
    let is_plain_left =
        matches!(t.horizontal_alignment, HA::Left) && matches!(t.vertical_alignment, VA::Baseline);
    let is_aligned = matches!(t.horizontal_alignment, HA::Aligned);
    let is_two_point = matches!(t.horizontal_alignment, HA::Aligned | HA::Fit);
    let ap = t.alignment_point.unwrap_or(t.insertion_point);
    let (ax, ay, az) = if !is_plain_left {
        (ap.x, ap.y, ap.z)
    } else {
        (0.0, 0.0, 0.0)
    };
    let position = position(t);
    vec![
        PropSection {
            title: t!("Text").into_owned(),
            props: vec![
                Property {
                    label: t!("Contents").into_owned(),
                    field: "content",
                    value: PropValue::PlainText(t.value.clone()),
                },
                Property {
                    label: t!("Style").into_owned(),
                    field: "style",
                    value: PropValue::Choice {
                        selected: if t.style.trim().is_empty() {
                            "Standard".into()
                        } else {
                            t.style.clone()
                        },
                        options: text_style_names.to_vec(),
                    },
                },
                ro(t!("Annotative").as_ref(), "annotative", "No"),
                Property {
                    label: t!("Justify").into_owned(),
                    field: "justify",
                    value: PropValue::Choice {
                        selected: text_justify_str(&t.horizontal_alignment, &t.vertical_alignment)
                            .to_string(),
                        options: [
                            "Left",
                            "Center",
                            "Right",
                            "Aligned",
                            "Middle",
                            "Fit",
                            "Top left",
                            "Top center",
                            "Top right",
                            "Middle left",
                            "Middle center",
                            "Middle right",
                            "Bottom left",
                            "Bottom center",
                            "Bottom right",
                        ]
                        .into_iter()
                        .map(str::to_string)
                        .collect(),
                    },
                },
                // A style that fixes its height fixes this text's too, so the
                // value shows read-only with a tooltip explaining why.
                crate::entities::common::text_height_prop(
                    t!("Height").as_ref(),
                    "height",
                    t.height,
                    &t.style,
                    !is_aligned,
                ),
                if is_two_point {
                    ro(
                        t!("Rotation").as_ref(),
                        "rotation",
                        crate::entities::common::format_angle(displayed_rotation(t)),
                    )
                } else {
                    edit_angle(t!("Rotation").as_ref(), "rotation", t.rotation.to_degrees())
                },
                edit_factor(t!("Width factor").as_ref(), "width_factor", t.width_factor),
                edit_angle(
                    t!("Obliquing").as_ref(),
                    "oblique_angle",
                    t.oblique_angle.to_degrees(),
                ),
                num_row(t!("Text alignment X").as_ref(), "align_x", ax, false),
                num_row(t!("Text alignment Y").as_ref(), "align_y", ay, false),
                num_row(t!("Text alignment Z").as_ref(), "align_z", az, false),
            ],
        },
        PropSection {
            title: t!("Geometry").into_owned(),
            props: vec![
                num_row(t!("Position X").as_ref(), "ins_x", position.x, true),
                num_row(t!("Position Y").as_ref(), "ins_y", position.y, true),
                num_row(t!("Position Z").as_ref(), "ins_z", position.z, true),
            ],
        },
        PropSection {
            title: t!("Misc").into_owned(),
            props: vec![
                Property {
                    label: t!("Upside down").into_owned(),
                    field: "upside_down",
                    value: PropValue::BoolToggle {
                        field: "upside_down",
                        value: t.generation_flags & 0x4 != 0,
                    },
                },
                Property {
                    label: t!("Backward").into_owned(),
                    field: "backward",
                    value: PropValue::BoolToggle {
                        field: "backward",
                        value: t.generation_flags & 0x2 != 0,
                    },
                },
            ],
        },
    ]
}

fn apply_geom_prop(t: &mut Text, field: &str, value: &str) {
    match field {
        "content" => {
            t.value = value.to_string();
            return;
        }
        "style" => {
            t.style = value.to_string();
            return;
        }
        "justify" => {
            let (h, v) = match value {
                "Left" => (HA::Left, VA::Baseline),
                "Center" => (HA::Center, VA::Baseline),
                "Right" => (HA::Right, VA::Baseline),
                "Aligned" => (HA::Aligned, VA::Baseline),
                "Middle" => (HA::Middle, VA::Baseline),
                "Fit" => (HA::Fit, VA::Baseline),
                "Top left" => (HA::Left, VA::Top),
                "Top center" => (HA::Center, VA::Top),
                "Top right" => (HA::Right, VA::Top),
                "Middle left" => (HA::Left, VA::Middle),
                "Middle center" => (HA::Center, VA::Middle),
                "Middle right" => (HA::Right, VA::Middle),
                "Bottom left" => (HA::Left, VA::Bottom),
                "Bottom center" => (HA::Center, VA::Bottom),
                "Bottom right" => (HA::Right, VA::Bottom),
                _ => return,
            };
            // It keeps the direction it had between its two points.
            t.rotation = displayed_rotation(t);
            t.horizontal_alignment = h;
            t.vertical_alignment = v;
            sync_text_alignment_point(t);
            return;
        }
        "upside_down" => {
            let set = if value == "toggle" {
                t.generation_flags & 0x4 == 0
            } else {
                value == "true"
            };
            if set {
                t.generation_flags |= 0x4;
            } else {
                t.generation_flags &= !0x4;
            }
            return;
        }
        "backward" => {
            let set = if value == "toggle" {
                t.generation_flags & 0x2 == 0
            } else {
                value == "true"
            };
            if set {
                t.generation_flags |= 0x2;
            } else {
                t.generation_flags &= !0x2;
            }
            return;
        }
        _ => {}
    }
    let kind = match field {
        "rotation" | "oblique_angle" => PropKind::Angle,
        "width_factor" => PropKind::Factor,
        _ => PropKind::Length,
    };
    let Some(v) = parse_prop(value, kind) else {
        return;
    };
    match field {
        "ins_x" | "ins_y" | "ins_z" => {
            let plain_left = matches!(t.horizontal_alignment, HA::Left)
                && matches!(t.vertical_alignment, VA::Baseline);
            let two_point = matches!(t.horizontal_alignment, HA::Aligned | HA::Fit);
            let target = if !plain_left && !two_point {
                let insertion = t.insertion_point;
                t.alignment_point.get_or_insert(insertion)
            } else {
                &mut t.insertion_point
            };
            match field {
                "ins_x" => target.x = v,
                "ins_y" => target.y = v,
                _ => target.z = v,
            }
        }
        "align_x" | "align_y" | "align_z" => {
            // Calculated display rows are intentionally not writable.
        }
        "height" if v > 0.0 && !matches!(t.horizontal_alignment, HA::Aligned) => t.height = v,
        "rotation" if !matches!(t.horizontal_alignment, HA::Aligned | HA::Fit) => {
            t.rotation = v.to_radians()
        }
        "width_factor" if v > 0.0 => t.width_factor = v,
        "oblique_angle" if (-85.0..=85.0).contains(&v) => t.oblique_angle = v.to_radians(),
        _ => {}
    }
}

fn apply_grip(t: &mut Text, grip_id: usize, apply: GripApply) {
    match apply {
        GripApply::Absolute(p) => {
            let target = if grip_id == 1 {
                let insertion = t.insertion_point;
                t.alignment_point.get_or_insert(insertion)
            } else {
                &mut t.insertion_point
            };
            target.x = p.x;
            target.y = p.y;
            target.z = p.z;
        }
        GripApply::Translate(d) => {
            t.insertion_point.x += d.x;
            t.insertion_point.y += d.y;
            t.insertion_point.z += d.z;
            if let Some(point) = t.alignment_point.as_mut() {
                point.x += d.x;
                point.y += d.y;
                point.z += d.z;
            }
        }
    }
}

fn apply_transform(t: &mut Text, tr: &EntityTransform) {
    let normal = t.normal;
    crate::entities::transform::apply_ocs_entity_transform(t, tr, normal, |entity, p1, p2| {
        crate::entities::transform::reflect_xy_point(
            &mut entity.insertion_point.x,
            &mut entity.insertion_point.y,
            p1,
            p2,
        );
        if let Some(ref mut a) = entity.alignment_point {
            crate::entities::transform::reflect_xy_point(&mut a.x, &mut a.y, p1, p2);
        }
        let dx = p2.x - p1.x;
        let dy = p2.y - p1.y;
        let line_angle = dy.atan2(dx);
        entity.rotation = 2.0 * line_angle - entity.rotation;
        entity.oblique_angle = -entity.oblique_angle;
    });
}

impl RenderConvertible for Text {
    fn to_render(&self, document: &document::Document) -> Option<RenderEntity> {
        Some(to_render_at_scale(self, document, 1.0))
    }
}

impl Grippable for Text {
    fn grips(&self) -> Vec<GripDef> {
        grips(self)
    }

    fn apply_grip(&mut self, grip_id: usize, apply: GripApply) {
        apply_grip(self, grip_id, apply);
    }

    fn grip_menu(&self, _grip_id: usize) -> Vec<crate::entities::object::GripMenuItem> {
        use crate::entities::object::{GripMenuAction, GripMenuItem};
        vec![
            GripMenuItem {
                label: "Stretch",
                action: GripMenuAction::Stretch,
            },
            GripMenuItem {
                label: "Move with Text",
                action: GripMenuAction::MoveWithText,
            },
            GripMenuItem {
                label: "Rotate",
                action: GripMenuAction::RotateText,
            },
        ]
    }

    fn apply_grip_menu(
        &mut self,
        _grip_id: usize,
        _action: crate::entities::object::GripMenuAction,
    ) {
        // Move-with-Text falls through to Stretch (single grip moves
        // the whole text); Rotate needs a follow-up angle handled by
        // `apply_grip_menu_value`.
    }

    fn grip_menu_value_prompt(
        &self,
        _grip_id: usize,
        action: crate::entities::object::GripMenuAction,
    ) -> Option<&'static str> {
        use crate::entities::object::GripMenuAction as A;
        match action {
            A::RotateText => Some("Rotation"),
            _ => None,
        }
    }

    fn apply_grip_menu_value(
        &mut self,
        _grip_id: usize,
        action: crate::entities::object::GripMenuAction,
        value: f64,
    ) {
        use crate::entities::object::GripMenuAction as A;
        if matches!(action, A::RotateText)
            && !matches!(self.horizontal_alignment, HA::Aligned | HA::Fit)
        {
            self.rotation = value.to_radians();
        }
    }
}

impl PropertyEditable for Text {
    fn geometry_properties(&self, text_style_names: &[String]) -> Vec<PropSection> {
        properties(self, text_style_names)
    }

    fn apply_geom_prop(&mut self, field: &str, value: &str) {
        apply_geom_prop(self, field, value);
    }
}

impl Transformable for Text {
    fn apply_transform(&mut self, t: &EntityTransform) {
        apply_transform(self, t);
    }
}

impl crate::entities::traits::TextContent for document::entities::Text {
    fn text_content(&self) -> Option<String> {
        Some(self.value.clone())
    }
    fn replace_text(&mut self, search: &str, rep: &str) {
        let search_lc = search.to_lowercase();
        if self.value.to_lowercase().contains(&search_lc) {
            self.value = self.value.replace(search, rep);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Group 71 = 4 mirrors a text over its baseline: it still runs to the
    /// right of its insertion point, with its letters hanging down. Only
    /// together with 2 (backward) is it half a turn.
    #[test]
    fn upside_down_text_is_mirrored_over_its_baseline() {
        use document::types::Vector3;
        let document = document::Document::new();
        // Where the text's own right and up point, as signs along x and y.
        let axes = |t: &Text| {
            let placed = text_run_placement_at_scale(t, &document, 1.0);
            let (sin, cos) = placed.rotation.sin_cos();
            ((cos * placed.width_factor).signum(), cos.signum(), sin.abs() < 1.0e-5)
        };
        let mut t = Text {
            value: "ABC".to_string(),
            height: 2.5,
            insertion_point: Vector3::new(10.0, 20.0, 0.0),
            ..Default::default()
        };
        for (flags, right, up) in [(0, 1.0, 1.0), (2, -1.0, 1.0), (4, 1.0, -1.0), (6, -1.0, -1.0)] {
            t.generation_flags = flags;
            assert_eq!(axes(&t), (right, up, true), "flags {flags}");
        }

        // Aligned upside-down text stays between its two points.
        t.generation_flags = 4;
        t.horizontal_alignment = HA::Aligned;
        t.alignment_point = Some(Vector3::new(40.0, 20.0, 0.0));
        assert_eq!(axes(&t), (1.0, -1.0, true));
        let placed = text_run_placement_at_scale(&t, &document, 1.0);
        assert!((placed.origin[0] - 10.0).abs() < 1.0e-4, "{:?}", placed.origin);
    }

    /// The drawing shows a text from the glyph atlas; what asks for its
    /// outlines gets those of the whole text as it is drawn.
    #[test]
    fn a_text_gives_the_outlines_of_its_run() {
        let mut t = Text::with_value("A%%uB", document::types::Vector3::new(4.0, 5.0, 0.0));
        t.height = 2.5;
        t.rotation = 0.5;
        let RenderObject::Text(groups) =
            to_render_at_scale(&t, &document::Document::new(), 1.0).object
        else {
            panic!("a text renders as text")
        };
        let [group, line] = groups.as_slice() else {
            panic!("the letters are one group and the line under them another")
        };
        assert!(line.run().is_none());
        let run = group.run().expect("a text is a run of glyphs");
        let traced = crate::text::lff::tessellate_text_run(
            [0.0, 0.0], 2.5, 0.5, 1.0, 0.0, 1.0, &run.font, &run.text,
        );
        let (strokes, fill_tris) = group.outlines();
        assert!(!strokes.is_empty());
        assert_eq!((strokes.into_owned(), fill_tris), traced);
    }

    /// A justified TEXT whose insertion point is the start of its baseline
    /// (as a file or JUSTIFYTEXT / MATCHPROP leaves it) shows one grip, at
    /// its justification point; Left shows the insertion point, Align and
    /// Fit both ends.
    #[test]
    fn a_justified_text_has_one_grip_at_its_justification_point() {
        use document::types::Vector3;
        let mut t = Text {
            value: "ABC".to_string(),
            height: 2.5,
            insertion_point: Vector3::new(10.0, 20.0, 0.0),
            ..Default::default()
        };
        let points = |t: &Text| -> Vec<(usize, [f64; 2])> {
            grips(t)
                .iter()
                .map(|g| (g.id, [g.world.x, g.world.y]))
                .collect()
        };
        assert_eq!(points(&t), vec![(0, [10.0, 20.0])], "Left");

        t.horizontal_alignment = HA::Center;
        t.vertical_alignment = VA::Middle;
        t.alignment_point = Some(Vector3::new(13.0, 21.25, 0.0));
        assert_eq!(points(&t), vec![(1, [13.0, 21.25])], "Middle Center");

        t.horizontal_alignment = HA::Fit;
        t.vertical_alignment = VA::Baseline;
        t.alignment_point = Some(Vector3::new(16.0, 20.0, 0.0));
        assert_eq!(
            points(&t),
            vec![(0, [10.0, 20.0]), (1, [16.0, 20.0])],
            "Fit"
        );
    }

    #[test]
    fn arabic_text_placement() {
        let t = Text {
            value: "بسم الله".to_string(),
            height: 2.5,
            insertion_point: document::types::Vector3::new(10.0, 20.0, 0.0),
            horizontal_alignment: HA::Left,
            ..Default::default()
        };

        let doc = document::Document::default();
        let placement = text_run_placement_at_scale(&t, &doc, 1.0);

        // Left alignment does not depend on the script: Arabic text starts
        // at the insertion point like any other.
        assert!(
            (placement.origin[0] - 10.0).abs() < 1e-9,
            "Left-aligned Arabic text starts at the insertion point: origin_x={}",
            placement.origin[0]
        );
    }
}
