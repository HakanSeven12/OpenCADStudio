//! Where the baseline of a justified line of text starts.
//!
//! A justified TEXT, ATTRIB or ATTDEF keeps two points: the alignment point
//! that places it, and the start of its baseline, as far from the first as the
//! letters reach. It is drawn here from the alignment point, and by many other
//! programs from the start. An edit that changes the letters, or moves the
//! alignment point alone, therefore takes the start along; until it did, an
//! edited text stood off its place everywhere else.
//!
//! An aligned or fitted text runs between its two points instead. It is drawn
//! here as large, or as wide, as that takes, and by many other programs with
//! the height and the width factor it stores, so an edit keeps those as well.

use std::sync::Arc;

use document::entities::{
    AttributeDefinition, AttributeEntity, HorizontalAlignment, Text, TextHorizontalAlignment as H,
    TextVerticalAlignment as V, VerticalAlignment,
};
use document::objects::{ObjectContextKind, ObjectType};
use document::types::{Vector2, Vector3};
use document::{Document, EntityType, Handle};
use rustc_hash::{FxHashMap, FxHashSet};

use crate::entities::annotative::{annotation_scales_in_xdictionary, as_dict, context_ratio_in};
use crate::entities::text::text_run_placement_at_scale;
use crate::text::font_face::Face;

/// A line of text with its two points.
#[derive(Clone, Copy)]
struct Line<'a> {
    value: &'a str,
    style: &'a str,
    height: f64,
    width_factor: f64,
    rotation: f64,
    /// Group 71: backward (2) and upside down (4).
    flags: i16,
    justification: (H, V),
    /// Its justification does not place it: a multi-line attribute stands in a
    /// box, and a text may lack the alignment point.
    unplaced: bool,
    start: Vector3,
    alignment: Vector3,
}

/// How far the alignment point lies from the start, along the baseline in
/// letter widths and over it in letter heights. Moving, turning or scaling a
/// text does not change it.
type Reach = [f64; 2];

impl<'a> Line<'a> {
    fn of(entity: &'a EntityType) -> Option<Self> {
        match entity {
            EntityType::Text(t) => Some(Self::of_text(t)),
            EntityType::AttributeDefinition(a) => Some(Self::of_definition(a)),
            EntityType::AttributeEntity(a) => Some(Self::of_attribute(a)),
            _ => None,
        }
    }

    fn of_text(t: &'a Text) -> Self {
        Self {
            value: &t.value,
            style: style_name(&t.style),
            height: t.height,
            width_factor: t.width_factor,
            rotation: t.rotation,
            flags: t.generation_flags,
            justification: (t.horizontal_alignment, t.vertical_alignment),
            unplaced: t.alignment_point.is_none(),
            start: t.insertion_point,
            alignment: t.alignment_point.unwrap_or(t.insertion_point),
        }
    }

    fn of_attribute(a: &'a AttributeEntity) -> Self {
        Self {
            value: &a.value,
            style: style_name(&a.text_style),
            height: a.height,
            width_factor: a.width_factor,
            rotation: a.rotation,
            flags: a.text_generation_flags,
            justification: as_in_text(a.horizontal_alignment, a.vertical_alignment),
            unplaced: a.is_multiline,
            start: a.insertion_point,
            alignment: a.alignment_point,
        }
    }

    /// A definition shows its tag.
    fn of_definition(a: &'a AttributeDefinition) -> Self {
        Self {
            value: &a.tag,
            style: style_name(&a.text_style),
            height: a.height,
            width_factor: a.width_factor,
            rotation: a.rotation,
            flags: a.text_generation_flags,
            justification: as_in_text(a.horizontal_alignment, a.vertical_alignment),
            unplaced: a.is_multiline,
            start: a.insertion_point,
            alignment: a.alignment_point,
        }
    }

    /// Whether the alignment point places it, so that its start follows from
    /// that. Left goes by its start, Align and Fit run between the two points.
    fn is_placed(&self) -> bool {
        let given = matches!(
            self.justification,
            (H::Aligned | H::Fit, _) | (H::Left, V::Baseline)
        );
        !given && !self.unplaced && self.height > 0.0
    }

    /// Whether it runs from its start to its alignment point.
    fn is_fitted(&self) -> bool {
        let way = self.alignment - self.start;
        matches!(self.justification.0, H::Aligned | H::Fit)
            && !self.unplaced
            && self.height > 0.0
            && !self.value.is_empty()
            && way.x.hypot(way.y) > 1e-9
    }

    /// The height and width factor that take its letters, as they are measured
    /// here, from one point to the other, and whether a stand-in was measured
    /// for a font this computer does not have.
    fn fitted(&self, document: &Document) -> ([f64; 2], bool) {
        let mut text = Text::with_value(self.value, self.start).with_height(self.height);
        (text.horizontal_alignment, text.vertical_alignment) = self.justification;
        text.alignment_point = Some(self.alignment);
        text.width_factor = self.width_factor;
        text.style = self.style.to_owned();
        let placed = text_run_placement_at_scale(&text, document, 1.0);
        // The one that an alignment does not change stays as it is, exactly.
        let size = match self.justification.0 {
            H::Aligned => [f64::from(placed.height), self.width_factor],
            _ => [self.height, f64::from(placed.width_factor.abs())],
        };
        (size, is_stand_in(&Face::resolve(&placed.font), &placed.font))
    }

    /// The height and width factor to store after an edit of `before`, when
    /// they are others than it has.
    fn refitted(&self, before: Option<&Line<'_>>, document: &Document) -> Option<[f64; 2]> {
        if !self.is_fitted() || is_vertical(self.style, document) {
            return None;
        }
        let points = |line: &Line<'_>| (line.start, line.alignment, line.justification);
        if before.is_some_and(|before| {
            points(before) == points(self) && self.keeps_the_letters_of(before, document)
        }) {
            return None;
        }
        let share = |[height, width]: [f64; 2], [h, w]: [f64; 2]| (height / h) * (width / w);
        let own = [self.height, self.width_factor];
        let (size, stand_in) = self.fitted(document);
        let mut off = 1.0;
        match before.filter(|before| before.is_fitted()) {
            // What the program that wrote it measured for the letters before
            // differs a little in the same font and more in a stand-in.
            Some(before) if self.keeps_the_style_of(before, document) => {
                let was = share(
                    [before.height, before.width_factor],
                    before.fitted(document).0,
                );
                let most = if stand_in { 0.25 } else { 0.1 };
                if (was - 1.0).abs() <= most {
                    off = was;
                }
            }
            Some(_) => {}
            // A new one can come from a drawing that another program wrote.
            None if stand_in && (share(own, size) - 1.0).abs() <= 0.25 => return None,
            None => {}
        }
        let size = match self.justification.0 {
            H::Aligned => [size[0] * off, size[1]],
            _ => [size[0], size[1] * off],
        };
        let differs = (share(own, size) - 1.0).abs() > 1e-5;
        (differs && size.iter().all(|part| part.is_finite() && *part > 0.0)).then_some(size)
    }

    /// The width and height of a letter. A backward text runs, and an upside
    /// down one stands, the other way.
    fn letter(&self) -> [f64; 2] {
        let width = match self.width_factor.abs() {
            own if own > 1e-9 => own,
            _ => 1.0,
        };
        let turned = |bit| if self.flags & bit != 0 { -1.0 } else { 1.0 };
        [self.height * width * turned(2), self.height * turned(4)]
    }

    fn reach(&self) -> Reach {
        let (sin, cos) = self.rotation.sin_cos();
        let (x, y) = (
            self.alignment.x - self.start.x,
            self.alignment.y - self.start.y,
        );
        let [across, up] = self.letter();
        [(x * cos + y * sin) / across, (y * cos - x * sin) / up]
    }

    /// The start that leaves the alignment point `reach` away.
    fn start_at(&self, [along, over]: Reach) -> Vector3 {
        let (sin, cos) = self.rotation.sin_cos();
        let [across, up] = self.letter();
        let (x, y) = (along * across, over * up);
        Vector3::new(
            self.alignment.x - (x * cos - y * sin),
            self.alignment.y - (x * sin + y * cos),
            self.start.z,
        )
    }

    /// The reach of its letters as they are measured here, and whether a
    /// stand-in was measured for a font this computer does not have.
    fn measured(&self, document: &Document) -> (Reach, bool) {
        let mut upright = Text::with_value(self.value, Vector3::ZERO).with_height(self.height);
        (upright.horizontal_alignment, upright.vertical_alignment) = self.justification;
        upright.alignment_point = Some(Vector3::ZERO);
        upright.width_factor = self.width_factor;
        upright.style = self.style.to_owned();
        let placed = text_run_placement_at_scale(&upright, document, 1.0);
        let [across, up] = Line { flags: 0, ..*self }.letter();
        let mut reach = [-placed.origin[0] / across, -placed.origin[1] / up];
        // A style that turns its letters over turns the pen, not the start: that
        // goes by the text's own flags.
        if let Some(style) = document.text_styles.get(self.style) {
            if style.is_backward() || style.is_upside_down() {
                reach[0] = reach[0].abs();
            }
            if style.is_upside_down() {
                reach[1] = -reach[1];
            }
        }
        (
            reach,
            is_stand_in(&Face::resolve(&placed.font), &placed.font),
        )
    }

    /// Whether its start is farther off than its letters could ever reach: no
    /// font has one twice as wide as it is high.
    fn starts_out_of_reach(&self) -> bool {
        let [along, over] = self.reach();
        // A little for the rounding of the turn: an empty line has no length.
        along.abs() > 2.0 * self.value.chars().count() as f64 + 1e-6 || over.abs() > 2.0
    }

    /// Whether something worked its start out. One still at the alignment point
    /// was left for saving to do.
    fn has_a_start(&self) -> bool {
        let [along, over] = self.reach();
        along.hypot(over) > 1e-6 && !self.starts_out_of_reach()
    }

    /// Whether its letters are drawn as those of `before`. A style that is gone
    /// was renamed.
    fn keeps_the_style_of(&self, before: &Line<'_>, document: &Document) -> bool {
        before.style.eq_ignore_ascii_case(self.style)
            || document.text_styles.get(before.style).is_none()
    }

    fn keeps_the_letters_of(&self, before: &Line<'_>, document: &Document) -> bool {
        self.value == before.value
            && self.justification.1 == before.justification.1
            && self.letter() == before.letter()
            && self.keeps_the_style_of(before, document)
    }

    /// Where this line starts after an edit of `before`.
    fn settled(&self, before: Option<&Line<'_>>, document: &Document) -> Vector3 {
        let mut start = self.start_at(self.settled_reach(before, document));
        // Both points are at the height of the text. An edit of the alignment
        // point alone takes the start there; one of both says where it is.
        if before.is_some_and(|b| b.start.z == self.start.z && b.alignment.z != self.alignment.z) {
            start.z = self.alignment.z;
        }
        start
    }

    fn settled_reach(&self, before: Option<&Line<'_>>, document: &Document) -> Reach {
        let placed = before.filter(|before| before.is_placed());
        let started = placed.filter(|before| before.has_a_start());
        let same_font = started.filter(|before| {
            before.justification == self.justification && self.keeps_the_style_of(before, document)
        });
        if let Some(before) = same_font.filter(|before| before.value == self.value) {
            return before.reach();
        }
        if self.value.is_empty() && self.has_a_start() {
            // No letters to measure. As far over its point as letters would
            // stand, and not beside it, the start is one that was given (#6047).
            return self.reach();
        }
        if is_vertical(self.style, document) {
            // Letters one under the other, which are not laid out here.
            return placed.unwrap_or(self).reach();
        }
        let (mut reach, stand_in) = self.measured(document);
        if let Some(before) = same_font {
            // The stored start tells how long the letters before were to the
            // program that wrote it. In the same font that differs by a fraction
            // of a letter, in a stand-in by up to a quarter of the length, and
            // correcting one digit must not move the text by that. A start
            // farther off was that of other letters.
            let (was, _) = before.measured(document);
            let stored = before.reach();
            let off = [stored[0] - was[0], stored[1] - was[1]];
            let font = if stand_in { 0.25 * was[0].abs() } else { 0.0 };
            if off.iter().all(|off| off.abs() <= font.max(0.35)) {
                // Fewer letters differ by less.
                let share = match reach[0] / was[0] {
                    share if share.is_finite() => share.clamp(0.0, 1.0),
                    _ => 1.0,
                };
                reach = [reach[0] + off[0] * share, reach[1] + off[1]];
            }
        }
        reach
    }

    /// Whether `start` is another point than the one it has.
    fn moves_to(&self, start: Vector3) -> bool {
        let rounding = 1e-6 * self.height + 1e-9 * (1.0 + self.alignment.length());
        let way = (start - self.start).length();
        way.is_finite() && way > rounding
    }
}

/// A text without a style is in Standard.
fn style_name(style: &str) -> &str {
    match style.trim() {
        "" => "Standard",
        name => name,
    }
}

fn is_vertical(style: &str, document: &Document) -> bool {
    let style = document.text_styles.get(style);
    style.is_some_and(|style| style.is_vertical)
}

fn as_in_text(h: HorizontalAlignment, v: VerticalAlignment) -> (H, V) {
    let h = match h {
        HorizontalAlignment::Left => H::Left,
        HorizontalAlignment::Center => H::Center,
        HorizontalAlignment::Right => H::Right,
        HorizontalAlignment::Aligned => H::Aligned,
        HorizontalAlignment::Middle => H::Middle,
        HorizontalAlignment::Fit => H::Fit,
    };
    let v = match v {
        VerticalAlignment::Baseline => V::Baseline,
        VerticalAlignment::Bottom => V::Bottom,
        VerticalAlignment::Middle => V::Middle,
        VerticalAlignment::Top => V::Top,
    };
    (h, v)
}

/// Whether `face` draws in place of `font`, which is not on this computer.
fn is_stand_in(face: &Face, font: &str) -> bool {
    match face {
        Face::Ttf { .. } => false,
        Face::Shx { path, .. } => !font.starts_with(path.as_str()),
        Face::WithBig { primary, .. } => is_stand_in(primary, font),
        // The strokes that come with the program.
        _ => true,
    }
}

/// What moving starts changed in a drawing.
#[derive(Default)]
pub struct Moved {
    pub entities: FxHashSet<Handle>,
    /// The representations at the annotation scales of a text are objects of
    /// their own: here they are as they were, for an undo to put back.
    pub scales: Vec<(Handle, ObjectType)>,
}

/// Takes the start of every justified text in `edited` along with its edit, at
/// each annotation scale the text has. Each entity comes as it was before the
/// edit, or with `None` when it is new.
pub fn follow_edits<'e>(
    document: &mut Document,
    edited: impl IntoIterator<Item = (Handle, Option<&'e EntityType>)>,
) -> Moved {
    // Worked out on the shared document first; only what changes is then taken
    // mutably.
    let mut found = Found::default();
    let mut definitions = Definitions::default();
    for (handle, before) in edited {
        let Some(after) = document.get_entity(handle) else {
            continue;
        };
        if !before.is_some_and(|before| std::ptr::eq(before, after)) {
            found.look_at(document, &mut definitions, before, after);
        }
    }
    found.write(document)
}

/// [`follow_edits`] for an entity on its way into the drawing.
pub fn follow_edit(document: &Document, before: Option<&EntityType>, entity: &mut EntityType) {
    let mut found = Found::default();
    found.look_at(document, &mut Definitions::default(), before, entity);
    for (_, index, start) in found.starts {
        set_start(entity, index, start);
    }
    for (_, index, size) in found.sizes {
        set_size(entity, index, size);
    }
}

fn set_size(entity: &mut EntityType, attribute: Option<usize>, [height, width]: [f64; 2]) {
    let (own_height, own_width) = match (entity, attribute) {
        (EntityType::Text(t), _) => (&mut t.height, &mut t.width_factor),
        (EntityType::AttributeDefinition(a), _) => (&mut a.height, &mut a.width_factor),
        (EntityType::AttributeEntity(a), _) => (&mut a.height, &mut a.width_factor),
        (EntityType::Insert(insert), Some(index)) => {
            let a = &mut insert.attributes[index];
            (&mut a.height, &mut a.width_factor)
        }
        _ => return,
    };
    (*own_height, *own_width) = (height, width);
}

fn set_start(entity: &mut EntityType, attribute: Option<usize>, start: Vector3) {
    match (entity, attribute) {
        (EntityType::Text(t), _) => t.insertion_point = start,
        (EntityType::AttributeDefinition(a), _) => a.insertion_point = start,
        (EntityType::AttributeEntity(a), _) => a.insertion_point = start,
        (EntityType::Insert(insert), Some(index)) => {
            insert.attributes[index].insertion_point = start;
        }
        _ => {}
    }
}

/// The entities that the texts and attributes `hosts` are in, as they stand in
/// `document`: an attribute is in its reference.
pub fn holders(document: &Document, hosts: &[Handle]) -> Vec<(Handle, Arc<EntityType>)> {
    let own = |host: &Handle| Some((*host, document.get_entity_arc(*host)?));
    let mut holders: Vec<_> = hosts.iter().filter_map(own).collect();
    let nested: FxHashSet<Handle> = hosts
        .iter()
        .copied()
        .filter(|host| document.get_entity(*host).is_none())
        .collect();
    if !nested.is_empty() {
        let holds_one = |a: &AttributeEntity| nested.contains(&a.common.handle);
        let references = document.entities().filter_map(|entity| match entity {
            EntityType::Insert(insert) if insert.attributes.iter().any(holds_one) => {
                own(&insert.common.handle)
            }
            _ => None,
        });
        holders.extend(references);
    }
    holders
}

/// [`follow_edits`] for texts and attributes whose fields got new values.
/// `before` is their [`holders`] ahead of that.
pub fn follow_new_values(document: &mut Document, before: &[(Handle, Arc<EntityType>)]) {
    let edited = before
        .iter()
        .map(|(handle, before)| (*handle, Some(&**before)));
    follow_edits(document, edited);
}

/// Gives the representations of `texts` at their annotation scales, where they
/// have none, the start their letters have there.
pub fn start_every_scale(document: &mut Document, texts: &[Handle]) {
    let mut found = Found::default();
    for entity in texts.iter().filter_map(|text| document.get_entity(*text)) {
        for (line, xdictionary) in lines_of(entity) {
            found.look_at_scales(document, &line, None, xdictionary);
        }
    }
    found.write(document);
}

/// The representations `copies` of `text` were given the points of `source`,
/// another one, or else of the text itself. Each starts as far from its point as
/// its size asks.
pub fn start_copies(
    document: &mut Document,
    text: Handle,
    source: Option<Handle>,
    copies: &[Handle],
) {
    let Some(entity) = document.get_entity(text) else {
        return;
    };
    let mut found = Found::default();
    for (line, xdictionary) in lines_of(entity) {
        let scales = scales_of(document, &line, xdictionary);
        let source = match source {
            Some(source) => scales
                .iter()
                .find(|(leaf, _)| *leaf == source)
                .map(|(_, there)| there),
            None => Some(&line),
        };
        let Some(source) = source.filter(|source| source.is_placed()) else {
            continue;
        };
        for (leaf, there) in scales.iter().filter(|(leaf, _)| copies.contains(leaf)) {
            found.move_scale(*leaf, there, there.start_at(source.reach()));
        }
    }
    found.write(document);
}

/// The lines an entity shows, each with its extension dictionary.
fn lines_of(entity: &EntityType) -> Vec<(Line<'_>, Option<Handle>)> {
    match entity {
        EntityType::Insert(insert) => insert
            .attributes
            .iter()
            .map(|a| (Line::of_attribute(a), a.common.xdictionary_handle))
            .collect(),
        _ => Line::of(entity)
            .map(|line| (line, entity.common().xdictionary_handle))
            .into_iter()
            .collect(),
    }
}

/// `line` at each of its annotation scales where its alignment point places it.
/// A scale has its own points, turn and horizontal justification.
fn scales_of<'a>(
    document: &Document,
    line: &Line<'a>,
    xdictionary: Option<Handle>,
) -> Vec<(Handle, Line<'a>)> {
    let Some(scales) = xdictionary.and_then(|d| annotation_scales_in_xdictionary(document, d))
    else {
        return Vec::new();
    };
    let leaves = as_dict(document, scales)
        .into_iter()
        .flat_map(|scales| &scales.entries);
    let there = |leaf: &Handle| {
        let Some(ObjectType::ObjectContextData(context)) = document.objects.get(leaf) else {
            return None;
        };
        let (mode, rotation, start, alignment, unplaced) = match &context.kind {
            ObjectContextKind::Text {
                horizontal_mode,
                rotation,
                insertion,
                alignment,
            } => (*horizontal_mode, *rotation, *insertion, *alignment, false),
            ObjectContextKind::MTextAttribute(a) => {
                let unplaced = line.unplaced;
                (
                    a.horizontal_mode,
                    a.rotation,
                    a.insertion,
                    a.alignment,
                    unplaced,
                )
            }
            _ => return None,
        };
        // One made while the text had no alignment point says 0, 0.
        let none = Vector2::new(0.0, 0.0);
        if alignment == none && (line.alignment.x, line.alignment.y) != (none.x, none.y) {
            return None;
        }
        let there = Line {
            height: line.height * context_ratio_in(document, scales, Some(context.scale))?,
            rotation,
            justification: (as_horizontal(mode), line.justification.1),
            unplaced,
            start: Vector3::new(start.x, start.y, 0.0),
            alignment: Vector3::new(alignment.x, alignment.y, 0.0),
            ..*line
        };
        there.is_placed().then_some((*leaf, there))
    };
    leaves.filter_map(|(_, leaf)| there(leaf)).collect()
}

fn as_horizontal(mode: i16) -> H {
    match mode {
        1 => H::Center,
        2 => H::Right,
        3 => H::Aligned,
        4 => H::Middle,
        5 => H::Fit,
        _ => H::Left,
    }
}

/// The attribute definitions of the blocks looked at so far.
#[derive(Default)]
struct Definitions<'a>(FxHashMap<&'a str, Vec<&'a AttributeDefinition>>);

impl<'a> Definitions<'a> {
    /// The definition of a new attribute that still has the start it got from
    /// there, worked out for the tag: its value is an edit of that line.
    fn line_carried_by(
        &mut self,
        document: &'a Document,
        block: &'a str,
        tag: &str,
        line: &Line<'_>,
    ) -> Option<Line<'a>> {
        let definitions = self.0.entry(block).or_insert_with(|| {
            let definition = |entity: &'a EntityType| match entity {
                EntityType::AttributeDefinition(definition) => Some(definition.as_ref()),
                _ => None,
            };
            document
                .entities_in_block(block)
                .filter_map(definition)
                .collect()
        });
        let definition = definitions
            .iter()
            .find(|d| d.tag.eq_ignore_ascii_case(tag))?;
        Some(Line::of_definition(definition)).filter(|definition| {
            definition.is_placed() && (definition.reach()[0] - line.reach()[0]).abs() < 1e-6
        })
    }
}

/// What an edit changed of a line.
#[derive(Clone, Copy, Default)]
struct Edit {
    /// How its letters look or how large they are.
    letters: bool,
    /// Those, or where they stand.
    any: bool,
}

/// The points to write.
#[derive(Default)]
struct Found {
    /// An attribute of a block reference is found by its place in the list.
    starts: Vec<(Handle, Option<usize>, Vector3)>,
    /// The height and width factor of a text that runs between two points.
    sizes: Vec<(Handle, Option<usize>, [f64; 2])>,
    scales: Vec<(Handle, Vector2)>,
}

impl Found {
    fn look_at<'d>(
        &mut self,
        document: &'d Document,
        definitions: &mut Definitions<'d>,
        before: Option<&EntityType>,
        after: &'d EntityType,
    ) {
        let before = before.filter(|b| std::mem::discriminant(*b) == std::mem::discriminant(after));
        let own = after.common();
        let EntityType::Insert(insert) = after else {
            if let Some(line) = Line::of(after) {
                let was = before.and_then(Line::of);
                let at = (own.handle, None);
                self.look_at_line(document, at, &line, was.as_ref(), own.xdictionary_handle);
            }
            return;
        };
        let before = match before {
            Some(EntityType::Insert(before)) => before.attributes.as_slice(),
            _ => &[],
        };
        for (index, a) in insert.attributes.iter().enumerate() {
            let line = Line::of_attribute(a);
            let handle = a.common.handle;
            let same = before.iter().enumerate().find(|(place, b)| {
                b.common.handle == handle && (!handle.is_null() || *place == index)
            });
            let was = match same {
                Some((_, before)) => Some(Line::of_attribute(before)),
                None if line.is_placed() => {
                    definitions.line_carried_by(document, &insert.block_name, &a.tag, &line)
                }
                None => None,
            };
            let at = (own.handle, Some(index));
            self.look_at_line(
                document,
                at,
                &line,
                was.as_ref(),
                a.common.xdictionary_handle,
            );
        }
    }

    fn look_at_line(
        &mut self,
        document: &Document,
        (entity, attribute): (Handle, Option<usize>),
        line: &Line<'_>,
        was: Option<&Line<'_>>,
        xdictionary: Option<Handle>,
    ) {
        let mut settled = *line;
        if line.is_placed() {
            settled.start = match was {
                // Saving works out a start still at the alignment point.
                None if !line.starts_out_of_reach() => line.start,
                // Its start placed it until now, and it got no other point.
                Some(was) if !was.is_placed() && line.alignment == Vector3::ZERO => line.start,
                _ => line.settled(was, document),
            };
            if line.moves_to(settled.start) {
                self.starts.push((entity, attribute, settled.start));
            }
        }
        // At its annotation scales it has points of its own for one height.
        let scaled = xdictionary
            .is_some_and(|d| annotation_scales_in_xdictionary(document, d).is_some());
        if let Some(size) = line.refitted(was, document).filter(|_| !scaled) {
            self.sizes.push((entity, attribute, size));
        }
        let edit = was.map(|was| {
            let letters = !line.keeps_the_letters_of(was, document);
            let placed = |line: &Line<'_>| {
                (
                    line.start,
                    line.alignment,
                    line.rotation,
                    line.justification.0,
                )
            };
            Edit {
                letters,
                any: letters || placed(line) != placed(was),
            }
        });
        self.look_at_scales(document, &settled, edit, xdictionary);
    }

    /// At another annotation scale a text lies as far from its point there, for
    /// its size, as it does at its own. One justified otherwise there has its
    /// letters measured for that.
    fn look_at_scales(
        &mut self,
        document: &Document,
        line: &Line<'_>,
        edit: Option<Edit>,
        xdictionary: Option<Handle>,
    ) {
        let edit = edit.unwrap_or_default();
        for (leaf, there) in scales_of(document, line, xdictionary) {
            let alike = there.justification == line.justification;
            let stays = !(if alike { edit.any } else { edit.letters });
            if stays && there.has_a_start() {
                continue;
            }
            if alike {
                self.move_scale(leaf, &there, there.start_at(line.reach()));
            } else if !is_vertical(line.style, document) {
                self.move_scale(leaf, &there, there.start_at(there.measured(document).0));
            }
        }
    }

    fn move_scale(&mut self, leaf: Handle, there: &Line<'_>, start: Vector3) {
        if there.moves_to(start) {
            self.scales.push((leaf, Vector2::new(start.x, start.y)));
        }
    }

    fn write(self, document: &mut Document) -> Moved {
        let mut moved = Moved::default();
        for (handle, attribute, start) in self.starts {
            moved.entities.insert(handle);
            if let Some(entity) = document.get_entity_mut(handle) {
                set_start(entity, attribute, start);
            }
        }
        for (handle, attribute, size) in self.sizes {
            moved.entities.insert(handle);
            if let Some(entity) = document.get_entity_mut(handle) {
                set_size(entity, attribute, size);
            }
        }
        for (leaf, start) in self.scales {
            let Some(object) = document.objects.get_mut(&leaf) else {
                continue;
            };
            moved.scales.push((leaf, object.clone()));
            if let ObjectType::ObjectContextData(context) = object {
                match &mut context.kind {
                    ObjectContextKind::Text { insertion, .. } => *insertion = start,
                    ObjectContextKind::MTextAttribute(a) => a.insertion = start,
                    _ => {}
                }
            }
        }
        moved
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use document::entities::Insert;

    const AT: Vector3 = Vector3 {
        x: 100.0,
        y: 50.0,
        z: 0.0,
    };

    /// `value` in `style`, justified on `AT` and starting where its letters do.
    fn justified(document: &Document, value: &str, style: &str, h: H, v: V) -> Text {
        let mut text = Text::with_value(value, AT).with_height(10.0);
        (text.horizontal_alignment, text.vertical_alignment) = (h, v);
        text.alignment_point = Some(AT);
        text.style = style.into();
        text.insertion_point = drawn_from(document, &text);
        text
    }

    fn drawn_from(document: &Document, text: &Text) -> Vector3 {
        let [x, y] = text_run_placement_at_scale(text, document, 1.0).origin;
        Vector3::new(x, y, 0.0)
    }

    fn near(a: Vector3, b: Vector3) -> bool {
        (a - b).length() < 1e-3
    }

    /// The height, or the width factor, that a text between two points stores
    /// is the one it is drawn with, after each edit of it.
    #[test]
    fn a_text_between_two_points_stores_the_size_it_is_drawn_with() {
        for justification in [H::Aligned, H::Fit] {
            let mut document = Document::new();
            let mut text = Text::with_value("hello", Vector3::ZERO).with_height(2.5);
            text.horizontal_alignment = justification;
            text.alignment_point = Some(Vector3::new(20.0, 0.0, 0.0));
            let drawn = |document: &Document, text: &Text| {
                let placed = text_run_placement_at_scale(text, document, 1.0);
                [placed.height as f64, placed.width_factor as f64]
            };
            let stored = |text: &Text| [text.height, text.width_factor];
            let alike = |a: [f64; 2], b: [f64; 2]| {
                (a[0] / b[0] - 1.0).abs() < 1e-4 && (a[1] / b[1] - 1.0).abs() < 1e-4
            };

            let mut entity = EntityType::Text(Box::new(text.clone()));
            let first = drawn(&document, &text);
            assert!(!alike(first, stored(&text)), "it is not stored yet");
            follow_edit(&document, None, &mut entity);
            let EntityType::Text(made) = &entity else { unreachable!() };
            assert!(alike(stored(made), first), "{justification:?}: {:?}", stored(made));
            let handle = document.add_entity(entity.clone()).expect("added");

            let edits: [fn(&mut Text); 2] = [
                |text| text.value = "hello again".into(),
                |text| text.alignment_point = Some(Vector3::new(60.0, 0.0, 0.0)),
            ];
            for edit in edits {
                let before = document.get_entity(handle).expect("the text").clone();
                if let Some(EntityType::Text(text)) = document.get_entity_mut(handle) {
                    edit(text);
                }
                follow_edits(&mut document, [(handle, Some(&before))]);
                let after = self::text(&document, handle);
                let EntityType::Text(before) = &before else { unreachable!() };
                assert!(!alike(stored(after), stored(before)), "{justification:?}");
                assert!(
                    alike(stored(after), drawn(&document, after)),
                    "{justification:?}: {:?}",
                    stored(after)
                );
            }

            // What another program measured a little otherwise stays that way.
            let part = usize::from(justification == H::Fit);
            if let Some(EntityType::Text(text)) = document.get_entity_mut(handle) {
                match part {
                    0 => text.height *= 1.05,
                    _ => text.width_factor *= 1.05,
                }
            }
            let before = document.get_entity(handle).expect("the text").clone();
            if let Some(EntityType::Text(text)) = document.get_entity_mut(handle) {
                text.alignment_point = Some(Vector3::new(120.0, 0.0, 0.0));
            }
            follow_edits(&mut document, [(handle, Some(&before))]);
            let EntityType::Text(before) = &before else { unreachable!() };
            let after = stored(self::text(&document, handle))[part];
            assert!((after / stored(before)[part] - 2.0).abs() < 1e-3, "{justification:?}: {after}");
        }
    }

    fn text(document: &Document, handle: Handle) -> &Text {
        match document.get_entity(handle) {
            Some(EntityType::Text(text)) => text,
            other => panic!("expected the text, got {other:?}"),
        }
    }

    /// Edits the text as a command does and closes the edit.
    fn edit(document: &mut Document, handle: Handle, change: impl FnOnce(&mut Text)) {
        let before = document.get_entity_arc(handle);
        match document.get_entity_mut(handle) {
            Some(EntityType::Text(text)) => change(text),
            other => panic!("expected the text, got {other:?}"),
        }
        follow_edits(document, [(handle, before.as_deref())]);
    }

    fn with_style(document: &mut Document, name: &str, font: &str) {
        let mut style = document::tables::TextStyle::new(name);
        style.font_file = font.into();
        style.handle = document.allocate_handle();
        document.text_styles.add(style).unwrap();
    }

    /// An empty field of a title block has no letters to measure: the start it
    /// is given stays (#6047).
    #[test]
    fn an_empty_attribute_keeps_the_start_it_is_given() {
        for turn in [0.0, std::f64::consts::FRAC_PI_2] {
            let mut document = Document::new();
            let point = Vector3::new(591.292319, 81.0, 0.0);
            let below = Vector3::new(1.25 * f64::sin(turn), -1.25 * f64::cos(turn), 0.0);
            let mut definition = AttributeDefinition::new("NOTE".into(), String::new(), String::new());
            definition.height = 2.5;
            definition.rotation = turn;
            definition.horizontal_alignment = HorizontalAlignment::Center;
            definition.vertical_alignment = VerticalAlignment::Middle;
            definition.alignment_point = point;
            definition.insertion_point = point + below;
            let mut record = document::tables::BlockRecord::new("TITLE");
            record.handle = document.allocate_handle();
            definition.common.owner_handle = record.handle;
            document.block_records.add(record).unwrap();
            document.add_entity(EntityType::AttributeDefinition(Box::new(definition.clone()))).unwrap();

            let mut attribute = AttributeEntity::new("NOTE".into(), String::new());
            attribute.height = 2.5;
            attribute.rotation = turn;
            attribute.horizontal_alignment = HorizontalAlignment::Center;
            attribute.vertical_alignment = VerticalAlignment::Middle;
            attribute.alignment_point = point;
            attribute.insertion_point = point + below;
            let mut insert = Insert::new("TITLE", Vector3::ZERO);
            insert.attributes.push(attribute.clone());
            let mut entity = EntityType::Insert(Box::new(insert));
            follow_edit(&document, None, &mut entity);
            let EntityType::Insert(insert) = &entity else { unreachable!() };
            assert!(near(insert.attributes[0].insertion_point, point + below), "turn {turn}");

            // Given again to one that had lost it.
            let mut lost = attribute.clone();
            lost.insertion_point = point;
            let mut again = EntityType::AttributeEntity(Box::new(attribute));
            follow_edit(&document, Some(&EntityType::AttributeEntity(Box::new(lost))), &mut again);
            let EntityType::AttributeEntity(again) = again else { unreachable!() };
            assert!(near(again.insertion_point, point + below), "turn {turn}");
        }
    }

    #[test]
    fn an_edited_text_starts_where_its_letters_do() {
        let mut document = Document::new();
        with_style(&mut document, "Other", "romans.shx");
        type Change = fn(&mut Text);
        let changes: [(&str, Change); 9] = [
            ("content", |t| t.value = "ABCDEFGHIJKL".into()),
            ("style", |t| t.style = "Other".into()),
            ("height", |t| t.height = 4.0),
            ("width", |t| t.width_factor = 0.5),
            ("rotation", |t| t.rotation = 0.7),
            ("another place", |t| {
                t.alignment_point = Some(Vector3::new(7.0, -3.0, 0.0))
            }),
            ("another start", |t| t.insertion_point = Vector3::ZERO),
            ("justification", |t| t.horizontal_alignment = H::Right),
            ("all", |t| {
                (t.value, t.height, t.rotation) = ("Wide WORDS".into(), 3.0, -1.2);
                (t.horizontal_alignment, t.vertical_alignment) = (H::Center, V::Top);
                t.alignment_point = Some(Vector3::new(6_300_000.0, 350_000.0, 0.0));
            }),
        ];
        for (h, v) in [
            (H::Center, V::Baseline),
            (H::Right, V::Baseline),
            (H::Middle, V::Baseline),
            (H::Left, V::Top),
            (H::Center, V::Middle),
            (H::Right, V::Bottom),
        ] {
            for (what, change) in changes {
                let made = justified(&document, "AB", "Standard", h, v);
                let handle = document.add_entity(EntityType::Text(Box::new(made))).unwrap();
                edit(&mut document, handle, change);
                let after = text(&document, handle);
                let expected = drawn_from(&document, after);
                assert!(
                    near(after.insertion_point, expected),
                    "{h:?} {v:?}, {what}: starts at {:?}, not at {expected:?}",
                    after.insertion_point
                );
            }
        }
    }

    /// A colour, or a slant, does not reach the start: what another program
    /// measured stays, to the last bit.
    #[test]
    fn a_start_that_does_not_depend_on_the_edit_stays() {
        let mut document = Document::new();
        let mut made = justified(&document, "ABCD", "Standard", H::Center, V::Baseline);
        made.insertion_point.x -= 0.7;
        let stored = made.insertion_point;
        let handle = document.add_entity(EntityType::Text(Box::new(made))).unwrap();
        edit(&mut document, handle, |t| {
            t.common.color = document::types::Color::Index(1);
            t.oblique_angle = 0.3;
        });
        assert_eq!(text(&document, handle).insertion_point, stored);
        let moved = Vector3::new(12.5, 3.25, 0.0);
        edit(&mut document, handle, |t| {
            t.insertion_point = t.insertion_point + moved;
            t.alignment_point = t.alignment_point.map(|p| p + moved);
        });
        assert!((text(&document, handle).insertion_point - (stored + moved)).length() < 1e-9);
    }

    /// Left, Align and Fit are placed by their start, which is the user's.
    #[test]
    fn a_text_placed_by_its_start_keeps_it() {
        let mut document = Document::new();
        for h in [H::Left, H::Aligned, H::Fit] {
            let mut made = Text::with_value("AB", Vector3::ZERO).with_height(10.0);
            made.horizontal_alignment = h;
            made.alignment_point = Some(AT);
            let handle = document.add_entity(EntityType::Text(Box::new(made))).unwrap();
            edit(&mut document, handle, |t| t.value = "ABCDEFGHIJKL".into());
            assert_eq!(
                text(&document, handle).insertion_point,
                Vector3::ZERO,
                "{h:?}"
            );
        }
    }

    /// The start of a file tells how long the letters were to the program that
    /// wrote it: a little otherwise than here in the same font, and more when
    /// the font is missing. Correcting one digit moves the start by that digit
    /// alone. A start that belongs to other letters tells nothing.
    #[test]
    fn a_corrected_digit_keeps_what_the_file_measured() {
        let mut document = Document::new();
        with_style(&mut document, "Missing", "no such font.shx");
        for (style, stored_as, kept_as) in [
            ("Standard", 1.05, 1.05),
            ("Missing", 1.2, 1.2),
            ("Missing", 3.0, 1.0),
            ("Standard", 0.0, 1.0),
        ] {
            let mut made = justified(&document, "REV 11", style, H::Center, V::Baseline);
            let half = AT.x - made.insertion_point.x;
            made.insertion_point.x = AT.x - half * stored_as;
            let handle = document.add_entity(EntityType::Text(Box::new(made))).unwrap();
            edit(&mut document, handle, |t| t.value = "REV 11.".into());
            let after = text(&document, handle);
            let dot = AT.x - drawn_from(&document, after).x - half;
            let shown = AT.x - after.insertion_point.x;
            let expected = half * kept_as + dot;
            assert!(
                (shown - expected).abs() < 1e-3,
                "{style} {stored_as}: {shown}, {expected}"
            );
        }
    }

    /// With a stand-in for a missing font the difference is a share of the
    /// length: a shorter text keeps its share, not all of it.
    #[test]
    fn a_shortened_text_keeps_its_share_of_the_difference() {
        let mut document = Document::new();
        with_style(&mut document, "Missing", "no such font.shx");
        let value = "PLAN AND PROFILE, SHEET 1";
        let mut made = justified(&document, value, "Missing", H::Right, V::Baseline);
        made.insertion_point.x = AT.x - 0.85 * (AT.x - made.insertion_point.x);
        let handle = document.add_entity(EntityType::Text(Box::new(made))).unwrap();
        edit(&mut document, handle, |t| t.value = "NO".into());
        let after = text(&document, handle);
        let drawn = AT.x - drawn_from(&document, after).x;
        let shown = AT.x - after.insertion_point.x;
        assert!((shown - 0.85 * drawn).abs() < 1e-3, "{shown}, {drawn}");
    }

    /// Under another name a style draws the same letters.
    #[test]
    fn a_renamed_style_keeps_the_start_of_the_file() {
        let mut document = Document::new();
        with_style(&mut document, "Notes", "no such font.shx");
        let mut made = justified(&document, "ABCD", "Notes", H::Center, V::Baseline);
        made.insertion_point.x -= 0.7;
        let stored = made.insertion_point;
        let handle = document.add_entity(EntityType::Text(Box::new(made))).unwrap();
        document.text_styles.rename("Notes", "Labels").unwrap();
        edit(&mut document, handle, |t| t.style = "Labels".into());
        assert_eq!(text(&document, handle).insertion_point, stored);
    }

    /// Letters one under the other are not laid out here. Their start, a column
    /// above the point, only goes along with the text.
    #[test]
    fn a_vertical_text_keeps_the_start_of_the_file() {
        let mut document = Document::new();
        with_style(&mut document, "Down", "romans.shx");
        document.text_styles.get_mut("Down").unwrap().is_vertical = true;
        let mut made = justified(&document, "ABCDEF", "Down", H::Center, V::Baseline);
        let column = Vector3::new(-4.0, 55.0, 0.0);
        made.insertion_point = AT + column;
        let handle = document.add_entity(EntityType::Text(Box::new(made))).unwrap();
        edit(&mut document, handle, |t| {
            t.common.color = document::types::Color::Index(1)
        });
        edit(&mut document, handle, |t| t.value = "ABCDEFGH".into());
        assert!(near(text(&document, handle).insertion_point, AT + column));
        let there = Vector3::new(7.0, -3.0, 0.0);
        edit(&mut document, handle, |t| t.alignment_point = Some(there));
        assert!(near(
            text(&document, handle).insertion_point,
            there + column
        ));
    }

    /// The two points are at the height of the text. The alignment point alone
    /// takes the start there; an edit of both, as FLATTEN makes, is as it says.
    #[test]
    fn a_text_starts_at_the_height_it_is_given() {
        let mut document = Document::new();
        for (what, from, to, height) in [
            ("a grip", (0.0, 0.0), (0.0, 7.0), 7.0),
            ("a move", (5.0, 5.0), (6.0, 6.0), 6.0),
            ("flattened", (5.0, 0.0), (0.0, 0.0), 0.0),
            ("flattened", (0.0, 5.0), (0.0, 0.0), 0.0),
        ] {
            let mut made = justified(&document, "AB", "Standard", H::Center, V::Baseline);
            made.insertion_point.z = from.0;
            made.alignment_point = Some(Vector3::new(AT.x, AT.y, from.1));
            let handle = document.add_entity(EntityType::Text(Box::new(made))).unwrap();
            edit(&mut document, handle, |t| {
                t.insertion_point.z = to.0;
                t.alignment_point = Some(Vector3::new(AT.x, AT.y, to.1));
            });
            let start = text(&document, handle).insertion_point;
            assert_eq!(start.z, height, "{what}: {start:?}");
        }
    }

    /// A text that its start placed has no alignment point yet. Justified
    /// without giving it one, it keeps the start it had.
    #[test]
    fn a_text_justified_without_a_point_keeps_its_start() {
        let mut document = Document::new();
        let mut attribute = AttributeEntity::new("NUMBER".into(), "12".into());
        attribute.height = 10.0;
        attribute.insertion_point = AT;
        attribute.common.handle = document.allocate_handle();
        let mut insert = Insert::new("BUBBLE", AT);
        insert.attributes.push(attribute);
        let handle = document.add_entity(EntityType::Insert(Box::new(insert))).unwrap();
        let before = document.get_entity_arc(handle);
        if let Some(EntityType::Insert(insert)) = document.get_entity_mut(handle) {
            insert.attributes[0].horizontal_alignment = HorizontalAlignment::Center;
        }
        follow_edits(&mut document, [(handle, before.as_deref())]);
        match document.get_entity(handle) {
            Some(EntityType::Insert(insert)) => {
                assert_eq!(insert.attributes[0].insertion_point, AT);
            }
            other => panic!("expected the reference, got {other:?}"),
        }
    }

    /// A backward text starts on the other side of its point and an upside down
    /// one over it, each by the text's own flag.
    #[test]
    fn a_text_turned_over_starts_on_the_other_side() {
        let mut document = Document::new();
        let made = justified(&document, "AB", "Standard", H::Center, V::Top);
        let mut upright = made.clone();
        upright.value = "ABCDEF".into();
        let start = drawn_from(&document, &upright) - AT;
        for (flags, x, y) in [(2, -1.0, 1.0), (4, 1.0, -1.0), (6, -1.0, -1.0)] {
            let handle = document.add_entity(EntityType::Text(Box::new(made.clone()))).unwrap();
            edit(&mut document, handle, |t| t.generation_flags = flags);
            edit(&mut document, handle, |t| t.value = "ABCDEF".into());
            let expected = AT + Vector3::new(start.x * x, start.y * y, 0.0);
            let found = text(&document, handle).insertion_point;
            assert!(
                near(found, expected),
                "{flags}: {found:?}, not {expected:?}"
            );
        }
    }

    /// A program that gives a new text no start of its own (a script writes
    /// the origin) gets the one of its letters. A copy keeps what it had.
    #[test]
    fn a_new_text_that_starts_nowhere_near_gets_its_start() {
        let mut document = Document::new();
        let made = justified(&document, "AB", "Standard", H::Center, V::Baseline);
        let expected = made.insertion_point;
        let mut copy = made.clone();
        copy.insertion_point.x -= 0.7;
        let kept = copy.insertion_point;
        let mut lost = made;
        lost.insertion_point = Vector3::ZERO;
        let lost = document.add_entity(EntityType::Text(Box::new(lost))).unwrap();
        let copy = document.add_entity(EntityType::Text(Box::new(copy))).unwrap();
        follow_edits(&mut document, [(lost, None), (copy, None)]);
        assert!(near(text(&document, lost).insertion_point, expected));
        assert_eq!(text(&document, copy).insertion_point, kept);
    }

    fn definition(document: &Document, tag: &str) -> AttributeDefinition {
        let line = justified(document, tag, "Standard", H::Center, V::Baseline);
        let mut definition = AttributeDefinition::new(tag.into(), String::new(), String::new());
        definition.horizontal_alignment = HorizontalAlignment::Center;
        definition.height = line.height;
        definition.alignment_point = AT;
        definition.insertion_point = line.insertion_point;
        definition
    }

    fn assert_attribute_starts_with_its_letters(document: &Document, handle: Handle, value: &str) {
        let Some(EntityType::Insert(insert)) = document.get_entity(handle) else {
            panic!("expected the reference");
        };
        let a = &insert.attributes[0];
        assert_eq!(a.value, value);
        let mut line = Text::with_value(value, AT).with_height(a.height);
        line.horizontal_alignment = H::Center;
        line.alignment_point = Some(a.alignment_point);
        line.rotation = a.rotation;
        let expected = drawn_from(document, &line);
        let start = a.insertion_point;
        assert!(
            near(start, expected),
            "{value}: starts at {start:?}, not at {expected:?}"
        );
    }

    /// A new attribute comes with the start of its definition, worked out for
    /// the tag; a new value then moves it like any edit.
    #[test]
    fn an_attribute_starts_where_its_value_does() {
        let mut document = Document::new();
        let tag = definition(&document, "NUMBER");
        crate::entities::doc_edit::define_block_raw_doc(
            &mut document,
            "BUBBLE",
            Vector3::ZERO,
            &[EntityType::AttributeDefinition(Box::new(tag.clone()))],
        );
        let mut insert = Insert::new("BUBBLE", Vector3::new(30.0, 40.0, 0.0));
        insert.set_x_scale(2.0);
        insert.set_y_scale(2.0);
        insert.set_z_scale(2.0);
        insert.rotation = 0.5;
        let place = crate::entities::block_ref::insert_transform_with_base(&insert, Vector3::ZERO);
        let mut a = AttributeEntity::from_definition(&tag, Some("1".into()));
        document::Entity::apply_transform(&mut a, &place);
        a.common.handle = document.allocate_handle();
        insert.attributes.push(a);
        let handle = document.add_entity(EntityType::Insert(Box::new(insert))).unwrap();
        follow_edits(&mut document, [(handle, None)]);
        assert_attribute_starts_with_its_letters(&document, handle, "1");

        let before = document.get_entity_arc(handle);
        if let Some(EntityType::Insert(insert)) = document.get_entity_mut(handle) {
            insert.attributes[0].value = "ABCDEFGHIJKL".into();
        }
        follow_edits(&mut document, [(handle, before.as_deref())]);
        assert_attribute_starts_with_its_letters(&document, handle, "ABCDEFGHIJKL");

        // The definition itself shows its tag.
        let handle = document
            .add_entity(EntityType::AttributeDefinition(Box::new(tag)))
            .unwrap();
        let before = document.get_entity_arc(handle);
        if let Some(EntityType::AttributeDefinition(d)) = document.get_entity_mut(handle) {
            d.tag = "ANOTHER_TAG".into();
        }
        follow_edits(&mut document, [(handle, before.as_deref())]);
        let expected = justified(&document, "ANOTHER_TAG", "Standard", H::Center, V::Baseline);
        match document.get_entity(handle) {
            Some(EntityType::AttributeDefinition(d)) => {
                assert!(near(d.insertion_point, expected.insertion_point));
            }
            other => panic!("expected the definition, got {other:?}"),
        }
    }

    /// `AB`, centred, at 1:10 and at 1:100. There it stands somewhere else.
    fn annotative(document: &mut Document) -> (Handle, [Handle; 2]) {
        use crate::entities::annotative::{create_annotation_context, ensure_scale_object};
        use document::objects::Scale;
        let scales = [10.0, 100.0].map(|scale| {
            ensure_scale_object(document, &Scale::new(&format!("1:{scale}"), 1.0, scale))
        });
        let made = justified(document, "AB", "Standard", H::Center, V::Baseline);
        let handle = document.add_entity(EntityType::Text(Box::new(made))).unwrap();
        for scale in scales {
            assert!(create_annotation_context(document, handle, scale));
        }
        at_scale(document, scales[1], |_, insertion, alignment| {
            *insertion = *insertion + AWAY;
            *alignment = *alignment + AWAY;
        });
        (handle, scales)
    }

    const AWAY: Vector2 = Vector2 { x: 400.0, y: -50.0 };

    fn at_scale(
        document: &mut Document,
        scale: Handle,
        change: impl FnOnce(&mut i16, &mut Vector2, &mut Vector2),
    ) {
        for object in document.objects.values_mut() {
            let ObjectType::ObjectContextData(context) = object else {
                continue;
            };
            if context.scale != scale {
                continue;
            }
            if let ObjectContextKind::Text {
                horizontal_mode,
                insertion,
                alignment,
                ..
            } = &mut context.kind
            {
                return change(horizontal_mode, insertion, alignment);
            }
        }
        panic!("the text is at the scale");
    }

    /// Where the text starts from its point at each of the scales.
    fn offsets(document: &Document, scales: [Handle; 2]) -> [Vector2; 2] {
        scales.map(|scale| {
            let mut offset = None;
            at_scale(
                &mut document.clone(),
                scale,
                |_, &mut insertion, &mut alignment| offset = Some(insertion - alignment),
            );
            offset.unwrap()
        })
    }

    fn assert_offsets(document: &Document, scales: [Handle; 2], expected: [f64; 2]) {
        let found = offsets(document, scales);
        for (found, expected) in found.iter().zip(expected) {
            let off = (found.x - expected).hypot(found.y);
            assert!(off < 1e-3, "{found:?}, not {expected}");
        }
    }

    /// An annotative text has a start of its own at each of its scales, from
    /// the moment it gets the scale.
    #[test]
    fn each_annotation_scale_gets_its_start() {
        let mut document = Document::new();
        let (handle, scales) = annotative(&mut document);
        let offset = text(&document, handle).insertion_point.x - AT.x;
        assert_offsets(&document, scales, [offset, 10.0 * offset]);
        let as_made = offsets(&document, scales);

        let before = document.get_entity_arc(handle);
        if let Some(EntityType::Text(text)) = document.get_entity_mut(handle) {
            text.value = "ABCDEFGHIJKL".into();
        }
        let were = follow_edits(&mut document, [(handle, before.as_deref())]).scales;
        let offset = text(&document, handle).insertion_point.x - AT.x;
        assert_offsets(&document, scales, [offset, 10.0 * offset]);
        assert_ne!(offsets(&document, scales), as_made);
        // Both representations changed, and come back as they were.
        assert_eq!(were.len(), 2);
        for (leaf, object) in were {
            document.objects.insert(leaf, object);
        }
        assert_eq!(offsets(&document, scales), as_made);
    }

    /// A scale is justified on its own. One justified otherwise keeps its start
    /// while the letters stay, and gets the one of its justification with new
    /// letters.
    #[test]
    fn a_scale_justified_otherwise_starts_for_itself() {
        let mut document = Document::new();
        let (handle, scales) = annotative(&mut document);
        let centred = text(&document, handle).insertion_point.x - AT.x;
        // Properties writes the scale on show along with the text.
        at_scale(&mut document, scales[0], |mode, _, _| *mode = 2);
        edit(&mut document, handle, |t| t.horizontal_alignment = H::Right);
        let right = text(&document, handle).insertion_point.x - AT.x;
        assert!(right < 1.5 * centred, "{right}, {centred}");
        assert_offsets(&document, scales, [right, 10.0 * centred]);

        edit(&mut document, handle, |t| t.value = "ABCDEFGHIJKL".into());
        let right = text(&document, handle).insertion_point.x - AT.x;
        let line = justified(
            &document,
            "ABCDEFGHIJKL",
            "Standard",
            H::Center,
            V::Baseline,
        );
        let centred = line.insertion_point.x - AT.x;
        assert_offsets(&document, scales, [right, 10.0 * centred]);
    }
}
