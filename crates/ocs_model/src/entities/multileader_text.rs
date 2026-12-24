//! The text of a multileader: an MTEXT whose place, direction and box its
//! context stores.

use document::entities::multileader::{TextAttachmentDirectionType, TextAttachmentPointType};
use document::entities::{
    FlowDirectionType, LeaderContentType, LineSpacingStyle, MultiLeader, TextAttachmentType,
};
use document::types::Vector3;
use document::{Document, EntityType, Handle};

use crate::entities::annotative::mleader_is_annotative;
use crate::entities::mtext_columns::MTextColumns;
use crate::entities::multileader::{
    active_vertical_attachment, attachment_column, block_content_insert, landing_end,
    meets_top_or_bottom, mleader_justify, mleader_justify_text, underlined_line,
    MLEADER_UNDERLINE_GAP,
};
use crate::entities::text_support::{
    layer_inline_color, layout_mtext, resolve_mtext_style, InlineColor, MTextLayout,
    MTextRenderOpts, MTextVAnchor, ResolvedTextStyle,
};
use crate::entities::transform::EntityTransform;

/// The angle a multileader's text reads at. `text_direction_negative` tells
/// which way the text was built from its leader and does not turn it
/// (measured).
pub fn reading_angle(ml: &MultiLeader) -> f64 {
    let direction = ml.context.text_direction;
    if direction.x.abs() > 1e-9 || direction.y.abs() > 1e-9 {
        direction.y.atan2(direction.x)
    } else {
        ml.context.text_rotation
    }
}

/// The point of the text's block that stands on its location: how far along it
/// is, 0 at the left and 1 at the right, and its row.
pub fn attachment_anchors(point: TextAttachmentPointType) -> (f32, MTextVAnchor) {
    let row = match (point as usize).saturating_sub(1) / 3 {
        0 => MTextVAnchor::Top,
        1 => MTextVAnchor::Middle,
        _ => MTextVAnchor::Bottom,
    };
    (attachment_column(point) as f32 * 0.5, row)
}

/// How many text heights away from where its landing asks for it a text may
/// stand and still be taken to belong there.
const STRAY: f64 = 8.0;

/// Whether nobody set the plane of a context, which is how this program and
/// some exporters leave it. The places it stores are then only near where they
/// belong.
fn has_no_plane(ml: &MultiLeader) -> bool {
    ml.context.base_point == Vector3::ZERO
}

/// A multileader's text at the scale it is shown in.
pub struct LeaderText<'a> {
    ml: &'a MultiLeader,
    style: ResolvedTextStyle,
    layer_color: Option<InlineColor>,
    /// From the sizes its context stores to those shown.
    pub scale: f64,
    pub height: f64,
    pub rotation: f64,
    /// The stored location, where it is at that scale.
    pub location: [f64; 3],
}

/// A multileader's text laid out where it is drawn.
pub struct PlacedText {
    pub insertion: [f64; 3],
    pub rotation: f64,
    pub layout: MTextLayout,
    /// The line along the text in the colour of its leader, end to end: the
    /// landing carried on under a line of the text, or the one over a text met
    /// from above or below.
    pub rule: Option<[[f64; 2]; 2]>,
}

impl PlacedText {
    /// The corners of a box of the layout, `pad` larger all around.
    pub fn corners(&self, [left, bottom, right, top]: [f32; 4], pad: f64) -> [[f64; 2]; 4] {
        let (sin, cos) = self.rotation.sin_cos();
        let [x0, y0] = [f64::from(left) - pad, f64::from(bottom) - pad];
        let [x1, y1] = [f64::from(right) + pad, f64::from(top) + pad];
        [[x0, y0], [x1, y0], [x1, y1], [x0, y1]].map(|[x, y]| {
            [
                self.insertion[0] + x * cos - y * sin,
                self.insertion[1] + x * sin + y * cos,
            ]
        })
    }
}

impl<'a> LeaderText<'a> {
    /// The text as it is stored.
    pub fn stored(ml: &'a MultiLeader, document: &Document) -> Option<Self> {
        let height = ml.text_height * overall_scale(ml);
        Self::new(ml, document, 1.0, height)
    }

    /// The text at the annotation scale `shown`, which is 1 unless the
    /// multileader is annotative.
    pub fn shown(ml: &'a MultiLeader, document: &Document, shown: f64) -> Option<Self> {
        if !mleader_is_annotative(document, ml) {
            return Self::stored(ml, document);
        }
        let scale = shown / ml.context.scale_factor;
        let scale = if scale.is_finite() && scale > 0.0 {
            scale
        } else {
            1.0
        };
        Self::new(ml, document, scale, ml.text_height * shown)
    }

    fn new(ml: &'a MultiLeader, document: &Document, scale: f64, default: f64) -> Option<Self> {
        let context = &ml.context;
        if ml.content_type != LeaderContentType::MText || context.text_string.is_empty() {
            return None;
        }
        let style = context
            .text_style_handle
            .and_then(|handle| document.text_styles.iter().find(|s| s.handle == handle))
            .map_or("STANDARD", |style| style.name.as_str());
        let [x, y] = about_the_leader(ml, context.text_location, scale);
        Some(Self {
            style: resolve_mtext_style(style, document),
            layer_color: layer_inline_color(&ml.common.layer, document),
            scale,
            height: if context.text_height > 0.0 {
                context.text_height * scale
            } else {
                default
            },
            rotation: reading_angle(ml),
            location: [x, y, context.text_location.z],
            ml,
        })
    }

    /// How far off its landing the text stands.
    pub fn landing_gap(&self) -> f64 {
        self.ml.context.landing_gap.max(0.0) * self.scale
    }

    fn vertical_flow(&self) -> bool {
        self.ml.context.text_flow_direction == FlowDirectionType::Vertical
    }

    fn columns(&self) -> MTextColumns {
        let context = &self.ml.context;
        if context.column_type == 0 || context.column_width <= 0.0 || self.vertical_flow() {
            return MTextColumns::default();
        }
        let scaled = |size: f64| (size * self.scale) as f32;
        MTextColumns {
            dynamic: context.column_type == 2,
            count: context.column_sizes.len().max(1),
            width: scaled(context.column_width),
            gutter: scaled(context.column_gutter),
            flow_reversed: context.column_flow_reversed,
            auto_height: context.text_height_automatic,
            heights: context
                .column_sizes
                .iter()
                .map(|&size| scaled(size))
                .collect(),
        }
    }

    fn options(&self) -> MTextRenderOpts<'_> {
        let context = &self.ml.context;
        let (attach_h_anchor, v_anchor) = attachment_anchors(context.text_attachment_point);
        let columns = self.columns();
        let width = if columns == MTextColumns::default() {
            context.text_width
        } else {
            context.column_width
        };
        MTextRenderOpts {
            layer_color: self.layer_color.clone(),
            value: &context.text_string,
            insertion: self.location,
            height: self.height as f32,
            rect_w: (width * self.scale) as f32,
            rotation: self.rotation as f32,
            style: &self.style,
            attach_h_anchor,
            v_anchor,
            line_spacing_factor: context.line_spacing_factor as f32,
            exact_line_spacing: context.line_spacing_style == LineSpacingStyle::Exactly,
            // A text with a width is as high as its lines, whatever the height
            // stored beside it (measured).
            rectangle_height: if width <= 0.0 || columns.active() {
                (context.text_boundary_height * self.scale) as f32
            } else {
                0.0
            },
            vertical_text: self.vertical_flow(),
            want_glyph_boxes: false,
            break_long_words: context.word_break,
            columns,
        }
    }

    /// The text laid out at its stored location.
    pub fn layout(&self) -> MTextLayout {
        let options = self.options();
        let mut layout = layout_mtext(&options);
        // Blanks draw nothing for a column to be as large as.
        let [left, _, right, _] = layout.local_bounds;
        if options.vertical_text && left <= right {
            layout.block = layout.local_bounds;
        }
        let width = layout.block[2] - layout.block[0];
        let Some((value, shift)) = mleader_justify_text(
            options.value,
            &mleader_justify(self.ml),
            options.attach_h_anchor,
            options.vertical_text,
            options.rect_w > 0.0,
            width,
        ) else {
            return layout;
        };
        // Justify aligns the lines inside the block the attachment point
        // placed: without a width each goes by its insertion, which slides
        // along the block.
        let (sin, cos) = self.rotation.sin_cos();
        let [x, y, z] = self.location;
        let along = f64::from(shift);
        let block = layout.block;
        let lines = layout_mtext(&MTextRenderOpts {
            value: &value,
            insertion: [x + cos * along, y + sin * along, z],
            ..options
        });
        MTextLayout {
            block,
            background: if shift == 0.0 {
                lines.background
            } else {
                vec![block]
            },
            ..lines
        }
    }

    /// How far above the text's location the line stands where the leader
    /// meets the text.
    fn attachment_row(&self, layout: &MTextLayout) -> f64 {
        let [_, bottom, _, top] = layout.block;
        let line = |i: usize| {
            let baseline = layout.line_baselines.get(i).copied().unwrap_or(0.0);
            (baseline, layout.line_caps.get(i).copied().unwrap_or(0.0))
        };
        let (first, first_cap) = line(0);
        let (last, last_cap) = line(layout.line_count.saturating_sub(1));
        // A line is as high as its letters and what hangs from the last line,
        // whichever it is: the first from the top of the text down, the last
        // from its bottom up (measured).
        let hanging = last - bottom;
        f64::from(match active_vertical_attachment(self.ml) {
            TextAttachmentType::TopOfTopLine => top,
            TextAttachmentType::MiddleOfTopLine => top - (first_cap + hanging) * 0.5,
            TextAttachmentType::MiddleOfText
            | TextAttachmentType::CenterOfText
            | TextAttachmentType::CenterOfTextOverline => (top + bottom) * 0.5,
            TextAttachmentType::MiddleOfBottomLine => bottom + (last_cap + hanging) * 0.5,
            TextAttachmentType::BottomOfBottomLine => bottom,
            TextAttachmentType::BottomLine => last - last_cap * MLEADER_UNDERLINE_GAP,
            TextAttachmentType::BottomOfTopLineUnderlineTopLine => first,
            TextAttachmentType::BottomOfTopLineUnderlineBottomLine
            | TextAttachmentType::BottomOfTopLineUnderlineAll => {
                first - first_cap * MLEADER_UNDERLINE_GAP
            }
        })
    }

    /// Which way the first leader reaches the text along its reading
    /// direction: 1 with it, -1 against it, 0 when it comes across.
    fn approach(&self) -> f64 {
        let direction = self
            .ml
            .context
            .leader_roots
            .first()
            .map(|root| root.direction);
        let Some(direction) = direction.filter(|d| d.x.hypot(d.y) > 1e-9) else {
            return 0.0;
        };
        let (sin, cos) = self.rotation.sin_cos();
        (direction.x * cos + direction.y * sin) / direction.x.hypot(direction.y)
    }

    /// How far the text would move, along its reading direction and up from
    /// it, to stand where the landing of its first leader asks for it. `None`
    /// without a leader.
    fn off_landing(&self, layout: &MTextLayout) -> Option<[f64; 2]> {
        let ml = self.ml;
        let root = ml.context.leader_roots.first()?;
        let [x, y] = self.along_the_text([
            self.location[0] - root.connection_point.x,
            self.location[1] - root.connection_point.y,
        ]);
        let approach = self.approach();
        if meets_top_or_bottom(ml) {
            // Centred over the point its leader comes up to, or under the one
            // it comes down to, one gap away (measured).
            let [left, bottom, right, top] = layout.block.map(f64::from);
            let gap = self.landing_gap();
            let up = if approach < 0.0 {
                -gap - top
            } else {
                gap - bottom
            };
            return Some([-x - (left + right) * 0.5, up - y]);
        }
        // Only a landing that runs along the text says how far it stands: the
        // edge that faces the leader, one gap past the end of the landing.
        let along = if approach.abs() > 0.5 {
            let reach = root.landing_distance.max(0.0) * self.scale + self.landing_gap();
            let edge = layout.block[if approach > 0.0 { 0 } else { 2 }];
            approach * reach - x - f64::from(edge)
        } else {
            0.0
        };
        Some([along, -y - self.attachment_row(layout)])
    }

    /// Whether a text that is `off` its landing cannot belong there.
    fn is_stray(&self, [along, up]: [f64; 2]) -> bool {
        along.hypot(up) > STRAY * self.height
    }

    /// A step of the drawing as one along the text and one up from it.
    fn along_the_text(&self, [x, y]: [f64; 2]) -> [f64; 2] {
        let (sin, cos) = self.rotation.sin_cos();
        [x * cos + y * sin, y * cos - x * sin]
    }

    /// A step along the text and one up from it as one of the drawing.
    fn across_the_drawing(&self, [along, up]: [f64; 2]) -> [f64; 2] {
        let (sin, cos) = self.rotation.sin_cos();
        [along * cos - up * sin, along * sin + up * cos]
    }

    /// Whether the edge of the text that faces its leader is off, which only
    /// its other edge or its middle is stored for: a font that is not there
    /// makes the text longer or shorter.
    fn misses_its_edge(&self, layout: &MTextLayout) -> bool {
        let approach = self.approach();
        let facing = if approach > 0.0 { 0 } else { 2 };
        layout.lacks_a_font
            && approach.abs() > 0.5
            && attachment_column(self.ml.context.text_attachment_point) != facing
    }

    /// The text laid out where it is drawn: at its stored location, unless
    /// that cannot be right. Then it goes by the landing.
    pub fn placed(&self) -> PlacedText {
        let mut layout = self.layout();
        let mut insertion = self.location;
        // One attached by its top or its bottom always keeps its place.
        let off = self
            .off_landing(&layout)
            .filter(|_| !meets_top_or_bottom(self.ml));
        let strays = off.is_some_and(|off| self.is_stray(off));
        let goes_by_the_landing = has_no_plane(self.ml) || self.misses_its_edge(&layout) || strays;
        if let Some(off) = off.filter(|_| goes_by_the_landing) {
            let [dx, dy] = self.across_the_drawing(off);
            insertion[0] += dx;
            insertion[1] += dy;
            for stroke in &mut layout.strokes {
                stroke.origin[0] += dx;
                stroke.origin[1] += dy;
            }
        }
        PlacedText {
            insertion,
            rotation: self.rotation,
            rule: self.rule(insertion, &layout, goes_by_the_landing),
            layout,
        }
    }

    /// The line along the text at `insertion`: from the end of the landing to
    /// the far side of the text. A text that was moved off its landing keeps
    /// its line, which starts at the base point of the content, and a framed
    /// one has none (measured).
    fn rule(
        &self,
        insertion: [f64; 3],
        layout: &MTextLayout,
        goes_by_the_landing: bool,
    ) -> Option<[[f64; 2]; 2]> {
        let ml = self.ml;
        let context = &ml.context;
        let root = context.leader_roots.first()?;
        if ml.text_frame {
            return None;
        }
        let attachment = active_vertical_attachment(ml);
        let over = attachment == TextAttachmentType::CenterOfTextOverline
            && root.text_attachment_direction == TextAttachmentDirectionType::Vertical;
        if !over && (meets_top_or_bottom(ml) || underlined_line(attachment, 1).is_none()) {
            return None;
        }
        let from_the_text =
            |[x, y]: [f64; 2]| self.along_the_text([x - insertion[0], y - insertion[1]]);
        let [left, bottom, right, top] = layout.block.map(f64::from);
        let (width, height, gap) = (right - left, self.height, self.landing_gap());
        let centred = |[x, y]: [f64; 2]| [x - width * 0.5, x + width * 0.5, y];
        let base = from_the_text(about_the_leader(ml, context.content_base_point, self.scale));
        let kept = match base {
            _ if over => centred(base),
            [x, y] if self.approach() < 0.0 => [x + gap, x + 2.0 * gap + width, y],
            [x, y] => [x, x + gap + width, y],
        };
        let landed = if over {
            centred(from_the_text([
                root.connection_point.x,
                root.connection_point.y,
            ]))
        } else {
            let [x, y] = from_the_text(landing_end(ml, root, self.scale));
            [left.min(x), right.max(x), y]
        };
        // Other builds of this program left the base point on the location of
        // the text or at the end of a landing on its other side.
        let is_kept = !goes_by_the_landing
            && context.content_base_point != context.text_location
            && kept[0] < left + height * 0.5
            && kept[1] > right - height * 0.5
            && (bottom - height..top + height).contains(&kept[2])
            && (kept[0] - landed[0]).abs().max((kept[1] - landed[1]).abs()) > height;
        let [from, to, up] = if is_kept { kept } else { landed };
        Some([from, to].map(|along| {
            let [x, y] = self.across_the_drawing([along, up]);
            [insertion[0] + x, insertion[1] + y]
        }))
    }
}

/// Set the places a multileader stores for its content where its landing asks
/// for them. The format draws by what is stored, so an edit of the text, its
/// attachment or the landing has to be followed by this.
pub fn settle(ml: &mut MultiLeader, document: &Document) {
    if let Some(places) = settled(ml, document) {
        places.store_in(ml);
    }
}

/// [`settle`] for a multileader of the drawing.
pub fn settle_in(document: &mut Document, handle: Handle) {
    let places = match document.get_entity(handle) {
        Some(EntityType::MultiLeader(ml)) => {
            settled(ml, document).filter(|places| *places != Places::of(ml))
        }
        _ => None,
    };
    let Some(places) = places else {
        return;
    };
    if let Some(EntityType::MultiLeader(ml)) = document.get_entity_mut(handle) {
        places.store_in(ml);
    }
}

/// Whether the text of a multileader is where its landing asks for it, so that
/// it has to be there after a mirror too: the size of the text says where, which
/// the transform alone does not know.
pub fn stands_by_its_landing(ml: &MultiLeader, document: &Document) -> bool {
    LeaderText::stored(ml, document).is_some_and(|text| {
        let off = text.off_landing(&text.layout());
        off.is_some_and(|[along, up]| along.hypot(up) < 0.1 * text.height)
    })
}

/// Apply `t` to an entity of `document`. A label that stood by its landing does so
/// after a mirror as well.
pub fn transform_in(entity: &mut EntityType, t: &EntityTransform, document: &Document) {
    let stood = matches!(t, EntityTransform::Mirror { .. })
        && matches!(&*entity, EntityType::MultiLeader(ml) if stands_by_its_landing(ml, document));
    crate::entities::dispatch::apply_transform(entity, t);
    if let (true, EntityType::MultiLeader(ml)) = (stood, entity) {
        settle(ml, document);
    }
}

/// Follow what a script or a plugin made of `was`: one that changes the text of a
/// label or how it is attached, but not where, leaves that to its landing.
pub fn follow_edit(was: &MultiLeader, ml: &mut MultiLeader, document: &Document) {
    if Places::of(was) == Places::of(ml) && was != ml && stands_by_its_landing(was, document) {
        settle(ml, document);
    }
}

/// Where a multileader stores its text, the base point of its content and its
/// block.
#[derive(Clone, Copy, PartialEq)]
struct Places([Vector3; 3]);

impl Places {
    fn of(ml: &MultiLeader) -> Self {
        let context = &ml.context;
        Self([
            context.text_location,
            context.content_base_point,
            context.block_content_location,
        ])
    }

    fn store_in(self, ml: &mut MultiLeader) {
        let context = &mut ml.context;
        [
            context.text_location,
            context.content_base_point,
            context.block_content_location,
        ] = self.0;
    }
}

/// The places the landing asks for.
fn settled(ml: &MultiLeader, document: &Document) -> Option<Places> {
    let Places([location, base, block]) = Places::of(ml);
    if let Some(insert) = block_content_insert(document, ml) {
        return Some(Places([location, base, insert.insert_point]));
    }
    let text = LeaderText::stored(ml, document)?;
    let root = ml.context.leader_roots.first()?;
    let layout = text.layout();
    let off = text.off_landing(&layout)?;
    let moved = |at: Vector3, step: [f64; 2]| {
        let [dx, dy] = text.across_the_drawing(step);
        Vector3::new(at.x + dx, at.y + dy, at.z)
    };
    let [left, bottom, right, top] = layout.block.map(f64::from);
    let gap = text.landing_gap();
    if meets_top_or_bottom(ml) {
        // Some exporters store a connection far from the text it is meant for.
        if text.is_stray(off) {
            return None;
        }
        let down = if text.approach() < 0.0 {
            top - bottom + 2.0 * gap
        } else {
            0.0
        };
        return Some(Places([
            moved(location, off),
            moved(root.connection_point, [0.0, -down]),
            block,
        ]));
    }
    let [x, y] = landing_end(ml, root, 1.0);
    // The line under the text starts one gap past the base point when the
    // leader comes against the reading direction.
    let back = if text.approach() < 0.0 {
        right - left + 2.0 * gap
    } else {
        0.0
    };
    let end = Vector3::new(x, y, root.connection_point.z);
    Some(Places([
        moved(location, off),
        moved(end, [-back, 0.0]),
        block,
    ]))
}

/// Whether a property says how large the content is or where it meets its leader,
/// so that [`settle`] has to follow it.
pub fn moves_the_content(field: &str) -> bool {
    matches!(
        field,
        "text_string"
            | "text_height"
            | "text_width"
            | "text_rotation"
            | "text_style_handle"
            | "text_flow_direction"
            | "text_attachment_direction"
            | "text_left_attachment"
            | "text_right_attachment"
            | "text_top_attachment"
            | "text_bottom_attachment"
            | "line_space_style"
            | "line_spacing"
            | "line_space_distance"
            | "landing_distance"
            | "landing_gap"
            | "scale_factor"
            | "conn_x"
            | "conn_y"
            | "conn_z"
            | "block_rotation"
            | "block_scale"
    )
}

/// Where a point of the content stands at `scale` times the stored one, which
/// moves everything about the end of the first leader.
fn about_the_leader(ml: &MultiLeader, point: Vector3, scale: f64) -> [f64; 2] {
    match ml.context.leader_roots.first() {
        Some(root) => {
            let end = root.connection_point;
            [
                end.x + (point.x - end.x) * scale,
                end.y + (point.y - end.y) * scale,
            ]
        }
        None => [point.x, point.y],
    }
}

/// The overall scale of a multileader, for a size its context leaves out.
fn overall_scale(ml: &MultiLeader) -> f64 {
    if ml.scale_factor.abs() > 1e-12 {
        ml.scale_factor
    } else {
        1.0
    }
}

#[cfg(test)]
mod tests {
    use document::entities::multileader::LeaderRoot;
    use document::tables::TextStyle;
    use rstest::rstest;

    use super::*;
    use crate::text::test_font::{bar_font, bear_shx_drawing};

    /// A label whose leader comes to the origin from the side it is told and
    /// lands ten units further, with a gap of two to its text: `B`s eight high
    /// in the font of [`bear_shx_drawing`], two of them 14 wide. Its context
    /// has a plane, as another program leaves it.
    fn label(document: &Document, value: &str, from_the_left: bool) -> MultiLeader {
        let mut ml = MultiLeader::default();
        ml.content_type = LeaderContentType::MText;
        let style = document
            .text_styles
            .get("BEAR")
            .expect("the style of the tests");
        let context = &mut ml.context;
        context.base_point = Vector3::new(1.0, 0.0, 0.0);
        context.text_style_handle = Some(style.handle);
        context.text_string = value.into();
        context.text_height = 8.0;
        context.landing_gap = 2.0;
        context.text_attachment_point = TextAttachmentPointType::TopLeft;
        let mut root = LeaderRoot::default();
        root.direction = Vector3::new(if from_the_left { 1.0 } else { -1.0 }, 0.0, 0.0);
        root.landing_distance = 10.0;
        context.leader_roots = vec![root];
        ml
    }

    fn attached(ml: &mut MultiLeader, attachment: TextAttachmentType) {
        ml.context.text_left_attachment = attachment;
        ml.context.text_right_attachment = attachment;
    }

    /// The lower left and the upper right corner of a label's text.
    fn corners(ml: &MultiLeader, document: &Document) -> [[f64; 2]; 2] {
        let text = LeaderText::stored(ml, document).expect("a text").placed();
        let [low, _, high, _] = text.corners(text.layout.block, 0.0);
        [low, high]
    }

    #[track_caller]
    fn assert_near(got: &[[f64; 2]], want: &[[f64; 2]]) {
        let near = |a: &[f64; 2], b: &[f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-3;
        assert!(
            got.len() == want.len() && got.iter().zip(want).all(|(a, b)| near(a, b)),
            "{got:?} is not {want:?}"
        );
    }

    /// Nothing but blanks, in a column too, is as large as nothing.
    #[test]
    fn a_label_of_blanks_stays_where_it_is() {
        let document = bear_shx_drawing();
        for vertical in [false, true] {
            let mut ml = label(&document, " ", false);
            if vertical {
                ml.context.text_flow_direction = FlowDirectionType::Vertical;
            }
            let [low, high] = corners(&ml, &document);
            assert!(
                [low, high].concat().iter().all(|side| side.abs() < 100.0),
                "{low:?} {high:?}"
            );
            settle(&mut ml, &document);
            let at = [ml.context.text_location, ml.context.content_base_point];
            assert!(
                at.iter().all(|at| at.x.abs().max(at.y.abs()) < 100.0),
                "{at:?}"
            );
        }
    }

    /// The format says where the text stands, by which of its nine points and
    /// along which direction. How the text was built from its leader, whose
    /// flag tells it runs against its direction, does not turn it (measured).
    #[rstest]
    #[case::top_left(TextAttachmentPointType::TopLeft, [[30.0, 12.0], [44.0, 20.0]])]
    #[case::middle(TextAttachmentPointType::MiddleCenter, [[23.0, 16.0], [37.0, 24.0]])]
    #[case::bottom_right(TextAttachmentPointType::BottomRight, [[16.0, 20.0], [30.0, 28.0]])]
    fn a_text_stands_where_it_is_stored(
        #[case] point: TextAttachmentPointType,
        #[case] want: [[f64; 2]; 2],
        #[values(true, false)] from_the_left: bool,
        #[values(true, false)] negative: bool,
    ) {
        let document = bear_shx_drawing();
        let mut ml = label(&document, "BB", from_the_left);
        ml.context.text_attachment_point = point;
        ml.context.text_location = Vector3::new(30.0, 20.0, 0.0);
        ml.text_direction_negative = negative;
        assert_near(&corners(&ml, &document), &want);
        // Upwards, about the same place.
        ml.context.text_direction = Vector3::new(0.0, 1.0, 0.0);
        let turned = want.map(|[x, y]| [30.0 - (y - 20.0), 20.0 + (x - 30.0)]);
        assert_near(&corners(&ml, &document), &turned);
    }

    /// Where the place cannot be right the text goes by its landing, one gap
    /// past the end of it and by the line the attachment names: in a label no
    /// program gave a plane, as those made here; in one left far from its
    /// leader; and where another font makes a text longer or shorter that is
    /// not stored by the side its leader comes from.
    #[rstest]
    #[case::stored(true, true, 0, 30.0, false)]
    #[case::no_plane(false, true, 0, 30.0, true)]
    #[case::not_far(true, true, 0, 70.0, false)]
    #[case::far(true, true, 0, 90.0, true)]
    #[case::another_font_by_the_near_side(true, false, 0, 30.0, false)]
    #[case::another_font_by_the_middle(true, false, 1, 30.0, true)]
    #[case::another_font_by_the_far_side(true, false, 2, 30.0, true)]
    fn a_text_goes_by_its_landing_when_it_must(
        #[case] has_plane: bool,
        #[case] has_font: bool,
        #[case] column: usize,
        #[case] x: f64,
        #[case] lands: bool,
        #[values(true, false)] from_the_left: bool,
    ) {
        use TextAttachmentPointType::{TopCenter, TopLeft, TopRight};
        let mut document = bear_shx_drawing();
        let mut nowhere = TextStyle::standard();
        nowhere.font_file = "ocs_no_such_font_for_labels.shx".into();
        document.text_styles.add_or_replace(nowhere);
        let mut ml = label(&document, "BB", from_the_left);
        attached(&mut ml, TextAttachmentType::BottomOfBottomLine);
        let (side, columns) = if from_the_left {
            (1.0, [TopLeft, TopCenter, TopRight])
        } else {
            (-1.0, [TopRight, TopCenter, TopLeft])
        };
        let context = &mut ml.context;
        context.text_location = Vector3::new(side * x, 20.0, 0.0);
        context.text_attachment_point = columns[column];
        if !has_plane {
            context.base_point = Vector3::ZERO;
        }
        if !has_font {
            context.text_style_handle = None;
        }
        let [low, high] = corners(&ml, &document);
        let near = if from_the_left { low[0] } else { high[0] };
        let (got, want) = if lands {
            ([near, low[1]], [side * 12.0, 0.0])
        } else {
            ([near, high[1]], [side * x, 20.0])
        };
        assert_near(&[got], &[want]);
    }

    /// Without a leader there is no landing to go by, nor a line to carry on.
    #[test]
    fn a_text_without_a_leader_stays() {
        let document = bear_shx_drawing();
        let mut ml = label(&document, "BB", true);
        attached(&mut ml, TextAttachmentType::BottomLine);
        ml.context.leader_roots.clear();
        ml.context.base_point = Vector3::ZERO;
        ml.context.text_location = Vector3::new(90.0, 20.0, 0.0);
        assert_near(&corners(&ml, &document), &[[90.0, 12.0], [104.0, 20.0]]);
        let text = LeaderText::stored(&ml, &document).unwrap().placed();
        assert_eq!(text.rule, None);
    }

    /// The landing is carried on under the text to its far side; from the base
    /// point of the content when the text was moved off its landing. A framed
    /// text has no such line, nor one met by its middle (measured).
    #[rstest]
    #[case::from_the_left(true, [12.0, 9.6], [10.0, 0.0], Some([[10.0, 0.0], [26.0, 0.0]]))]
    #[case::from_the_right(false, [-26.0, 9.6], [-28.0, 0.0], Some([[-26.0, 0.0], [-10.0, 0.0]]))]
    #[case::moved(true, [30.0, 20.0], [29.0, 12.0], Some([[29.0, 12.0], [45.0, 12.0]]))]
    #[case::moved_from_the_right(
        false, [-60.0, 20.0], [-62.0, 12.0], Some([[-60.0, 12.0], [-44.0, 12.0]])
    )]
    // Older builds left the base point where the text is.
    #[case::base_point_on_the_text(true, [12.0, 9.6], [12.0, 9.6], Some([[10.0, 0.0], [26.0, 0.0]]))]
    fn a_landing_goes_on_under_its_text(
        #[case] from_the_left: bool,
        #[case] at: [f64; 2],
        #[case] base: [f64; 2],
        #[case] want: Option<[[f64; 2]; 2]>,
    ) {
        let document = bear_shx_drawing();
        let mut ml = label(&document, "BB", from_the_left);
        ml.context.text_location = Vector3::new(at[0], at[1], 0.0);
        ml.context.content_base_point = Vector3::new(base[0], base[1], 0.0);
        let rule = |ml: &MultiLeader| LeaderText::stored(ml, &document).unwrap().placed().rule;
        attached(&mut ml, TextAttachmentType::MiddleOfTopLine);
        assert_eq!(rule(&ml), None);
        attached(&mut ml, TextAttachmentType::BottomLine);
        assert_near(&rule(&ml).unwrap_or_default(), &want.unwrap_or_default());
        ml.text_frame = true;
        assert_eq!(rule(&ml), None);
    }

    /// A leader from above or below meets the text at its connection point,
    /// under a line as wide as the text where the attachment asks for one.
    #[test]
    fn a_leader_from_above_ends_on_a_line_over_the_text() {
        let document = bear_shx_drawing();
        let mut ml = label(&document, "BB", true);
        ml.text_attachment_direction = TextAttachmentDirectionType::Vertical;
        ml.text_top_attachment = TextAttachmentType::CenterOfTextOverline;
        let root = &mut ml.context.leader_roots[0];
        root.text_attachment_direction = TextAttachmentDirectionType::Vertical;
        root.direction = Vector3::new(0.0, -1.0, 0.0);
        ml.context.text_attachment_point = TextAttachmentPointType::TopCenter;
        ml.context.text_location = Vector3::new(0.0, -2.0, 0.0);
        let text = LeaderText::stored(&ml, &document).unwrap().placed();
        assert_near(&[[text.insertion[0], text.insertion[1]]], &[[0.0, -2.0]]);
        assert_near(&text.rule.unwrap_or_default(), &[[-7.0, 0.0], [7.0, 0.0]]);
        ml.text_top_attachment = TextAttachmentType::CenterOfText;
        assert_eq!(
            LeaderText::stored(&ml, &document).unwrap().placed().rule,
            None
        );
    }

    /// An edit leaves the place and the base point stored where the landing
    /// asks for them, so that the label reads the same in a program that takes
    /// both as they are. The lines are 40/3 apart.
    #[rstest]
    #[case::middle(TextAttachmentType::MiddleOfText, 32.0 / 3.0)]
    #[case::bottom(TextAttachmentType::BottomOfBottomLine, 64.0 / 3.0)]
    #[case::line_under_the_last(TextAttachmentType::BottomLine, 64.0 / 3.0 + 1.6)]
    #[case::line_under_the_first(TextAttachmentType::BottomOfTopLineUnderlineBottomLine, 9.6)]
    fn an_edited_label_is_stored_as_it_is_drawn(
        #[case] attachment: TextAttachmentType,
        #[case] up: f64,
    ) {
        let document = bear_shx_drawing();
        for (from_the_left, point, x, base) in [
            (true, TextAttachmentPointType::TopLeft, 12.0, 10.0),
            (true, TextAttachmentPointType::TopRight, 26.0, 10.0),
            (false, TextAttachmentPointType::TopLeft, -26.0, -28.0),
            (false, TextAttachmentPointType::TopRight, -12.0, -28.0),
        ] {
            let mut ml = label(&document, "BB\\PB", from_the_left);
            attached(&mut ml, attachment);
            ml.context.text_attachment_point = point;
            ml.context.base_point = Vector3::ZERO;
            let drawn = corners(&ml, &document);
            settle(&mut ml, &document);
            let place = |point: Vector3| [point.x, point.y];
            assert_near(&[place(ml.context.text_location)], &[[x, up]]);
            assert_near(&[place(ml.context.content_base_point)], &[[base, 0.0]]);
            ml.context.base_point = Vector3::new(1.0, 0.0, 0.0);
            assert_near(&corners(&ml, &document), &drawn);
        }
    }

    /// The middle of a line is that of its own letters, whatever the height of
    /// the label's.
    #[rstest]
    #[case(TextAttachmentType::MiddleOfTopLine, 0)]
    #[case(TextAttachmentType::MiddleOfBottomLine, 1)]
    fn a_landing_meets_the_middle_of_a_line(
        #[case] attachment: TextAttachmentType,
        #[case] line: usize,
    ) {
        let document = bear_shx_drawing();
        let mut ml = label(&document, "{\\H2;BB}\\P{\\H4;B}", true);
        ml.context.base_point = Vector3::ZERO;
        attached(&mut ml, attachment);
        let text = LeaderText::stored(&ml, &document).unwrap().placed();
        assert_eq!(text.layout.line_caps, [2.0, 4.0]);
        let middle = text.layout.line_baselines[line] + text.layout.line_caps[line] * 0.5;
        assert!(
            (text.insertion[1] + f64::from(middle)).abs() < 1e-3,
            "{middle}"
        );
    }

    /// What hangs from the last line counts for the middle of either, and what
    /// hangs from another one does not (measured).
    #[rstest]
    #[case("J", true)]
    #[case("A\\PJ", true)]
    #[case("J\\PA", false)]
    fn a_landing_counts_what_hangs_from_the_last_line(#[case] value: &str, #[case] hangs: bool) {
        let document = bear_shx_drawing();
        let font = bar_font(&format!("Hanging {}", value.replace('\\', "")));
        for (attachment, first) in [
            (TextAttachmentType::MiddleOfTopLine, true),
            (TextAttachmentType::MiddleOfBottomLine, false),
        ] {
            let mut ml = label(&document, &format!("\\f{font};{value}"), true);
            ml.context.base_point = Vector3::ZERO;
            attached(&mut ml, attachment);
            let text = LeaderText::stored(&ml, &document).unwrap().placed();
            let layout = &text.layout;
            let last = layout.line_count - 1;
            let line = if first { 0 } else { last };
            let hanging = layout.line_baselines[last] - layout.block[1];
            assert_eq!(hanging > 0.1 * layout.line_caps[0], hangs, "{hanging}");
            let cap = layout.line_caps[line];
            assert!((layout.block[3] - layout.line_baselines[0] - layout.line_caps[0]).abs() < 1e-3);
            let middle = layout.line_baselines[line] + (cap - hanging) * 0.5;
            assert!((text.insertion[1] + f64::from(middle)).abs() < 1e-3, "{value}: {middle}");
        }
    }

    fn mirror(angle: f64) -> EntityTransform {
        let (sin, cos) = angle.to_radians().sin_cos();
        EntityTransform::Mirror {
            p1: glam::DVec3::new(0.0, -10.0, 0.0),
            p2: glam::DVec3::new(cos, sin - 10.0, 0.0),
            working_normal: glam::DVec3::Z,
        }
    }

    /// Mirrored across an axis through (0, -10), a label is read as it was and
    /// stands by its landing again: its text turns with it and hangs from the
    /// other side only when it turned back to be read (measured).
    #[rstest]
    fn a_mirrored_label_stands_by_its_landing(
        #[values(true, false)] from_the_left: bool,
        #[values((90.0, 0.0, true), (0.0, 0.0, false), (30.0, 60.0, false))] axis: (f64, f64, bool),
        #[values(1.0, 2.0)] columns: f64,
    ) {
        let (axis, reads, swaps) = axis;
        let document = bear_shx_drawing();
        let mut ml = label(&document, "BB\\PB", from_the_left);
        let near = if from_the_left {
            TextAttachmentPointType::TopLeft
        } else {
            TextAttachmentPointType::TopRight
        };
        ml.context.text_attachment_point = near;
        ml.context.base_direction = Vector3::new(1.0, 0.0, 0.0);
        ml.context.base_vertical = Vector3::new(0.0, 1.0, 0.0);
        ml.context.column_width = columns;
        attached(&mut ml, TextAttachmentType::MiddleOfTopLine);
        settle(&mut ml, &document);
        let mut entity = EntityType::MultiLeader(Box::new(ml.clone()));
        transform_in(&mut entity, &mirror(axis), &document);
        let EntityType::MultiLeader(after) = entity else {
            panic!("still a label");
        };
        assert!((reading_angle(&after).to_degrees() - reads).abs() < 1e-6);
        assert_eq!(after.context.text_attachment_point != near, swaps);
        assert_eq!(
            after.context.column_width, columns,
            "it is as large as it was"
        );
        let plane = after.context.base_direction;
        assert!((plane.y.atan2(plane.x).to_degrees() - reads).abs() < 1e-6);
        assert!(stands_by_its_landing(&after, &document));
        // Where its landing asks for it and nowhere else.
        let mut settled = after.clone();
        settle(&mut settled, &document);
        for (a, b) in [
            (after.context.text_location, settled.context.text_location),
            (
                after.context.content_base_point,
                settled.context.content_base_point,
            ),
        ] {
            assert!((a - b).length() < 1e-6, "{a:?} {b:?}");
        }
        // And as far above the landing as before.
        let above = |ml: &MultiLeader| {
            let root = &ml.context.leader_roots[0];
            let (sin, cos) = reading_angle(ml).sin_cos();
            let off = ml.context.text_location - root.connection_point;
            off.y * cos - off.x * sin
        };
        assert!((above(&after) - above(&ml)).abs() < 1e-6);
    }

    /// One that its leader meets at the top or the bottom stands over the point
    /// the leader comes up to, or under the one it comes down to, a gap of two
    /// away; a level mirror takes it to the other side (measured). An exported
    /// one that is far from there stays where it is.
    #[rstest]
    #[case::over(10.0, [[-7.0, 12.0], [7.0, 20.0]], [0.0, 10.0])]
    #[case::under(-10.0, [[-7.0, -20.0], [7.0, -12.0]], [0.0, -22.0])]
    fn a_label_over_or_under_its_leader(
        #[case] to: f64,
        #[case] want: [[f64; 2]; 2],
        #[case] base: [f64; 2],
    ) {
        use crate::entities::multileader::end_leaders_at_connection;
        let document = bear_shx_drawing();
        let mut ml = label(&document, "BB", true);
        ml.text_attachment_direction = TextAttachmentDirectionType::Vertical;
        let root = &mut ml.context.leader_roots[0];
        root.connection_point = Vector3::new(0.0, to, 0.0);
        let mut line = document::entities::LeaderLine::default();
        line.points = vec![Vector3::new(-20.0, 0.0, 0.0)];
        root.lines = vec![line];
        end_leaders_at_connection(&mut ml);
        settle(&mut ml, &document);
        assert_near(&corners(&ml, &document), &want);
        let stored = ml.context.content_base_point;
        assert_near(&[[stored.x, stored.y]], &[base]);

        let mut entity = EntityType::MultiLeader(Box::new(ml.clone()));
        transform_in(&mut entity, &mirror(0.0), &document);
        let EntityType::MultiLeader(mirrored) = entity else {
            panic!("still a label");
        };
        let [low, high] = want;
        let across = [[low[0], -20.0 - high[1]], [high[0], -20.0 - low[1]]];
        assert_near(&corners(&mirrored, &document), &across);

        ml.context.text_location.y += 100.0;
        let far = corners(&ml, &document);
        settle(&mut ml, &document);
        assert_near(&corners(&ml, &document), &far);
    }

    /// A script that gives a label more lines leaves its place to its landing;
    /// one that moves it, or a label that stands somewhere else, keeps it.
    #[test]
    fn a_label_edited_whole_follows_its_landing() {
        let document = bear_shx_drawing();
        let mut was = label(&document, "BB", true);
        attached(&mut was, TextAttachmentType::MiddleOfText);
        settle(&mut was, &document);
        let edited = |was: &MultiLeader, by: f64| {
            let mut ml = was.clone();
            ml.context.text_string = "BB\\PB".into();
            ml.context.text_location.x += by;
            follow_edit(was, &mut ml, &document);
            ml.context.text_location
        };
        assert_near(
            &[[edited(&was, 0.0).x, edited(&was, 0.0).y]],
            &[[12.0, 32.0 / 3.0]],
        );
        assert_eq!(
            edited(&was, 5.0),
            was.context.text_location + Vector3::new(5.0, 0.0, 0.0)
        );
        was.context.text_location.x += 9.0;
        assert_eq!(edited(&was, 0.0), was.context.text_location);
    }

    /// Its columns are as large as its letters, and as wide as it is told.
    #[test]
    fn the_columns_of_a_label_go_with_its_size() {
        use crate::entities::multileader::{apply_transform, set_text, set_text_width};
        let document = bear_shx_drawing();
        let mut ml = label(&document, "BB", true);
        ml.context.column_type = 1;
        ml.context.column_width = 20.0;
        ml.context.column_gutter = 4.0;
        ml.context.column_sizes = vec![30.0, 30.0];
        let twice = EntityTransform::Scale {
            center: glam::DVec3::ZERO,
            factor: 2.0,
        };
        apply_transform(&mut ml, &twice);
        let context = &ml.context;
        assert_eq!((context.column_width, context.column_gutter), (40.0, 8.0));
        assert_eq!(context.column_sizes, [60.0, 60.0]);
        set_text_width(&mut ml, 50.0);
        assert_eq!(
            (ml.context.text_width, ml.context.column_width),
            (50.0, 50.0)
        );
        // The height kept beside a text without columns is that text's.
        ml.context.text_boundary_height = 60.0;
        set_text(&mut ml, "B".into());
        assert_eq!(ml.context.text_boundary_height, 60.0);
        ml.context.column_type = 0;
        set_text(&mut ml, "BB".into());
        assert_eq!(ml.context.text_boundary_height, 0.0);
    }

    /// A label that has no plane is given none by a move, on its own or as a
    /// member of a block, and so its text goes on following its landing.
    #[test]
    fn a_moved_label_goes_on_following_its_landing() {
        use crate::entities::transform::EntityTransform;
        let document = bear_shx_drawing();
        let mut ml = label(&document, "BB", true);
        ml.context.base_point = Vector3::ZERO;
        let moved = corners(&ml, &document).map(|[x, y]| [x + 100.0, y + 50.0]);
        let step = EntityTransform::Translate(glam::DVec3::new(100.0, 50.0, 0.0));
        let mut alone = ml.clone();
        crate::entities::multileader::apply_transform(&mut alone, &step);
        let mut member = document::EntityType::MultiLeader(Box::new(ml));
        crate::entities::insert::translate_member(&mut member, Vector3::new(100.0, 50.0, 0.0));
        let document::EntityType::MultiLeader(member) = member else {
            panic!("still a label");
        };
        for ml in [alone, *member] {
            assert_eq!(ml.context.base_point, Vector3::ZERO);
            assert_near(&corners(&ml, &document), &moved);
        }
    }

    /// A long word breaks between letters only in a label that asks for it.
    #[test]
    fn a_label_says_whether_its_words_break() {
        let document = bear_shx_drawing();
        let mut ml = label(&document, "BBBB", true);
        ml.context.text_width = 20.0;
        for (breaks, lines) in [(true, 2), (false, 1)] {
            ml.context.word_break = breaks;
            let text = LeaderText::stored(&ml, &document).unwrap();
            assert_eq!(text.layout().line_count, lines);
        }
    }

    /// The columns of a label are those of an MTEXT.
    #[test]
    fn a_label_sets_its_text_in_columns() {
        let document = bear_shx_drawing();
        let mut ml = label(&document, "B\\PB", true);
        let context = &mut ml.context;
        context.column_type = 1;
        context.column_sizes = vec![0.0; 2];
        context.column_width = 20.0;
        context.column_gutter = 4.0;
        context.text_boundary_height = 8.0;
        let layout = LeaderText::stored(&ml, &document).unwrap().layout();
        let at: Vec<_> = layout.strokes.iter().map(|stroke| stroke.origin).collect();
        assert_eq!(layout.columns, 2);
        assert_near(&at, &[[0.0, -8.0], [24.0, -8.0]]);
    }

    /// At another annotation scale everything grows about the end of the
    /// leader.
    #[test]
    fn a_label_grows_about_the_end_of_its_leader() {
        let document = bear_shx_drawing();
        let mut ml = label(&document, "BB", true);
        ml.enable_annotation_scale = true;
        ml.context.scale_factor = 10.0;
        ml.context.leader_roots[0].connection_point = Vector3::new(5.0, 5.0, 0.0);
        ml.context.text_location = Vector3::new(30.0, 20.0, 0.0);
        let text = LeaderText::shown(&ml, &document, 20.0).unwrap();
        assert_eq!((text.scale, text.height), (2.0, 16.0));
        assert_eq!(text.location, [55.0, 35.0, 0.0]);
        assert_eq!(text.landing_gap(), 4.0);
    }
}
