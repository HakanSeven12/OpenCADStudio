// MLEADER: pick the arrow and elbow, then edit the text.

use document::entities::{
    AttributeDefinition, LeaderContentType, MultiLeader, MultiLeaderPathType,
};
use document::types::Vector3;
use document::EntityType;
use glam::{DVec3, Mat4, Vec3};

use crate::command::{CadCommand, CmdOption, CmdResult, InputKind, WorkingPlane};
use crate::entities::multileader_plane::dvec;
use crate::modules::{IconKind, ModuleEvent, ToolDef};
use crate::scene::model::wire_model::WireModel;
use crate::t;
use crate::command::result::HostRequest;
use crate::command::result::DocumentEdit;

pub const ICON: IconKind = IconKind::Svg(include_bytes!("../../../../../assets/icons/mleader.svg"));

pub fn tool() -> ToolDef {
    ToolDef {
        id: "MLEADER",
        label: "MLeader",
        icon: ICON,
        event: ModuleEvent::Command("MLEADER".to_string()),
    }
}

thread_local! {
    /// The creation order and the last Options choice carry over to the next
    /// MLEADER of the session.
    static LAST_ORDER: std::cell::Cell<u8> = const { std::cell::Cell::new(CreationOrder::ArrowFirst as u8) };
}
thread_local! {
    static LAST_OPTION: std::cell::Cell<u8> = const { std::cell::Cell::new(MlOption::Exit as u8) };
}

pub struct MLeaderCommand {
    verts: Vec<DVec3>,
    /// Content first: the width between the text box corners.
    box_width: Option<f64>,
    /// The Options prompt's default (the option chosen last).
    last_option: MlOption,
    plane: WorkingPlane,
    style: Option<document::objects::MultiLeaderStyle>,
    display_scale: f64,
    order: CreationOrder,
    step: Step,
    content_type: LeaderContentType,
    path_type: MultiLeaderPathType,
    enable_landing: bool,
    landing_length: f64,
    max_points: usize,
    first_angle: Option<f64>,
    second_angle: Option<f64>,
    /// MLEADERLAYER as the laYer option shows it (empty: the current layer).
    layer: String,
    /// The laYer option changed MLEADERLAYER.
    layer_set: bool,
    text: String,
    /// XDATA the new leader gets.
    mark: Option<document::xdata::ExtendedDataRecord>,
    picked_entity: Option<EntityType>,
    selected_mtext: Option<document::entities::MText>,
    block_sources: Vec<(String, document::Handle)>,
    block_handle: Option<document::Handle>,
    layers: Vec<String>,
    text_styles: Vec<(String, document::Handle)>,
    /// A block-content leader parked for its placement and attribute
    /// values, with the point its block centre goes to.
    pending: Option<(MultiLeader, Option<Vector3>)>,
    attributes: Vec<AttributeDefinition>,
    attribute_values: Vec<(usize, String)>,
    attribute_index: usize,
    /// The content block's extents and base point, measured by the host.
    block_geom: Option<(Option<[f64; 4]>, Vector3)>,
    /// Content first: the attribute values were asked right after the block
    /// was placed, before the arrowhead.
    attrs_done: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CreationOrder {
    ArrowFirst,
    LandingFirst,
    ContentFirst,
}

impl CreationOrder {
    fn last() -> Self {
        match LAST_ORDER.get() {
            1 => Self::LandingFirst,
            2 => Self::ContentFirst,
            _ => Self::ArrowFirst,
        }
    }
}

/// The MLEADER Options prompt's choices, in prompt order.
#[derive(Clone, Copy, PartialEq, Eq)]
enum MlOption {
    LeaderType,
    Landing,
    ContentType,
    MaxPoints,
    FirstAngle,
    SecondAngle,
    Layer,
    Exit,
}

impl MlOption {
    fn last() -> Self {
        match LAST_OPTION.get() {
            0 => Self::LeaderType,
            1 => Self::Landing,
            2 => Self::ContentType,
            3 => Self::MaxPoints,
            4 => Self::FirstAngle,
            5 => Self::SecondAngle,
            6 => Self::Layer,
            _ => Self::Exit,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    PickPoints,
    Options,
    LeaderType,
    Landing,
    LandingLength,
    ContentType,
    MaxPoints,
    FirstAngle,
    SecondAngle,
    Layer,
    PreEnterText,
    SelectMText,
    BlockSource,
    Attribute,
}

impl Default for MLeaderCommand {
    fn default() -> Self {
        Self::new()
    }
}

impl MLeaderCommand {
    pub fn new() -> Self {
        Self {
            verts: Vec::new(),
            box_width: None,
            last_option: MlOption::last(),
            plane: WorkingPlane::default(),
            style: None,
            display_scale: 1.0,
            order: CreationOrder::last(),
            step: Step::PickPoints,
            content_type: LeaderContentType::MText,
            path_type: MultiLeaderPathType::StraightLineSegments,
            enable_landing: true,
            landing_length: 2.5,
            max_points: 2,
            first_angle: None,
            second_angle: None,
            layer: String::new(),
            layer_set: false,
            text: String::new(),
            mark: None,
            picked_entity: None,
            selected_mtext: None,
            block_sources: Vec::new(),
            block_handle: None,
            layers: Vec::new(),
            text_styles: Vec::new(),
            pending: None,
            attributes: Vec::new(),
            attribute_values: Vec::new(),
            attribute_index: 0,
            block_geom: None,
            attrs_done: false,
        }
    }

    pub fn with_style(
        style: document::objects::MultiLeaderStyle,
        annotation_multiplier: f64,
    ) -> Self {
        let display_scale = if style.is_annotative {
            annotation_multiplier
        } else {
            style.scale_factor
        };
        Self {
            verts: Vec::new(),
            box_width: None,
            last_option: MlOption::last(),
            plane: WorkingPlane::default(),
            style: Some(style.clone()),
            display_scale,
            order: CreationOrder::last(),
            step: Step::PickPoints,
            content_type: (style.content_type as i16).into(),
            path_type: (style.path_type as i16).into(),
            enable_landing: style.enable_landing,
            landing_length: style.landing_distance,
            // No maximum (0) lets the leader take any number of points.
            max_points: if style.max_leader_points <= 0 {
                0
            } else {
                style.max_leader_points.max(2) as usize
            },
            first_angle: (style.first_segment_angle.abs() > 1.0e-12)
                .then_some(style.first_segment_angle),
            second_angle: (style.second_segment_angle.abs() > 1.0e-12)
                .then_some(style.second_segment_angle),
            layer: String::new(),
            layer_set: false,
            text: style.default_text.clone(),
            mark: None,
            picked_entity: None,
            selected_mtext: None,
            block_sources: Vec::new(),
            block_handle: style.block_content_handle,
            layers: Vec::new(),
            text_styles: Vec::new(),
            pending: None,
            attributes: Vec::new(),
            attribute_values: Vec::new(),
            attribute_index: 0,
            block_geom: None,
            attrs_done: false,
        }
    }

    pub fn with_drawing_resources(
        mut self,
        block_sources: Vec<(String, document::Handle)>,
        layers: Vec<String>,
        text_styles: Vec<(String, document::Handle)>,
    ) -> Self {
        self.block_sources = block_sources;
        self.layers = layers;
        self.text_styles = text_styles;
        self
    }

    /// Start from the drawing's MLEADERLAYER (`None`: the current layer).
    pub fn with_layer(mut self, layer: Option<String>) -> Self {
        self.layer = layer.unwrap_or_default();
        self
    }

    /// A leader with `text`, not asked for, and `mark` in its XDATA.
    pub fn with_marked_text(mut self, text: String, mark: document::xdata::ExtendedDataRecord) -> Self {
        self.text = text;
        self.mark = Some(mark);
        self.content_type = LeaderContentType::MText;
        self
    }

    fn set_layer(&mut self, layer: &str) {
        self.layer = layer.to_string();
        self.layer_set = true;
    }

    fn point_limit(&self) -> usize {
        if self.order == CreationOrder::ContentFirst {
            2
        } else if self.max_points == 0 {
            usize::MAX
        } else {
            self.max_points.max(2)
        }
    }

    /// Run an Options choice; it becomes the prompt's default.
    fn choose_option(&mut self, option: MlOption) {
        self.last_option = option;
        LAST_OPTION.set(option as u8);
        self.step = match option {
            MlOption::LeaderType => Step::LeaderType,
            MlOption::Landing => Step::Landing,
            MlOption::ContentType => Step::ContentType,
            MlOption::MaxPoints => Step::MaxPoints,
            MlOption::FirstAngle => Step::FirstAngle,
            MlOption::SecondAngle => Step::SecondAngle,
            MlOption::Layer => Step::Layer,
            MlOption::Exit => Step::PickPoints,
        };
    }

    fn finish(&mut self) -> CmdResult {
        if self.verts.len() < 2 {
            return CmdResult::Cancel;
        }
        let local: Vec<DVec3> = self
            .verts
            .iter()
            .map(|point| self.plane.to_local(*point))
            .collect();
        let (leader_points, content_point) = match self.order {
            CreationOrder::ArrowFirst => (local, None),
            CreationOrder::LandingFirst => {
                let mut points = local;
                points.reverse();
                (points, None)
            }
            CreationOrder::ContentFirst => {
                let mut content = local[0];
                let arrow = local[1];
                let sign = if content.x >= arrow.x { 1.0 } else { -1.0 };
                // Text left of the arrow hangs from the box's right edge.
                if sign < 0.0 {
                    content.x += self.box_width.unwrap_or(0.0);
                }
                let elbow = DVec3::new(
                    content.x - sign * self.landing_length * self.display_scale,
                    content.y,
                    content.z,
                );
                (vec![arrow, elbow], Some(content))
            }
        };
        let mut ml = build_mleader(
            &self.text,
            &leader_points,
            content_point,
            Mat4::IDENTITY,
            self.style.as_ref(),
            self.display_scale,
        );
        ml.content_type = self.content_type;
        ml.path_type = self.path_type;
        // New multileaders reach their text and keep no wrap width unless
        // the content-first box gave one; the text flows by its style.
        ml.extend_leader_to_text = self.style.as_ref().is_none_or(|s| s.unknown_flag_298);
        ml.context.text_width = self.box_width.unwrap_or(0.0);
        ml.context.text_flow_direction =
            document::entities::multileader::FlowDirectionType::ByStyle;
        ml.enable_landing = self.enable_landing;
        ml.enable_dogleg = self.enable_landing;
        ml.dogleg_length = self.landing_length;
        if self.content_type == LeaderContentType::Block {
            ml.block_content_handle = self.block_handle;
        }
        for root in &mut ml.context.leader_roots {
            root.landing_distance = self.landing_length * self.display_scale;
            for line in &mut root.lines {
                line.path_type = self.path_type;
            }
        }
        // The content picked first says where the landing ends, and the last
        // point of the leader where the leader does.
        if content_point.is_none() {
            crate::entities::multileader::end_leaders_at_connection(&mut ml);
        } else if let Some(root) = ml.context.leader_roots.first_mut() {
            let landing = root.direction * root.landing_distance;
            root.connection_point = ml.context.content_base_point - landing;
        }
        normalize_content_context(&mut ml);
        if let Some(source) = &self.selected_mtext {
            let scale = self.display_scale.max(1.0e-12);
            ml.text_height = source.height / scale;
            ml.context.text_height = source.height;
            ml.context.text_width = crate::entities::mtext::defined_width(source);
            // It reads on as the paragraph does in the drawing.
            let stored = source
                .dwg_x_direction
                .unwrap_or_else(|| Vector3::new(source.rotation.cos(), source.rotation.sin(), 0.0));
            let reading = self.plane.vector_to_local(dvec(stored)).with_z(0.0);
            let reading = reading.normalize_or(DVec3::X);
            ml.context.text_rotation = reading.y.atan2(reading.x);
            ml.context.text_direction = v3(reading);
            ml.context.line_spacing_factor = source.line_spacing_factor;
            ml.context.line_spacing_style = source.line_spacing_style;
            ml.text_color = source.common.color;
            ml.context.text_color = source.common.color;
            ml.text_frame = source.background_fill_flags & 0x10 != 0;
            // MTEXT bit 1 fills, bit 2 fills with the background: an MLEADER
            // keeps them in codes 292 and 291.
            ml.context.background_mask_fill_on = source.background_fill_flags & 0x01 != 0;
            ml.context.background_fill_enabled = source.background_fill_flags & 0x02 != 0;
            ml.context.background_scale_factor = source.background_scale;
            ml.context.background_fill_color = source.background_color;
            ml.context.background_transparency = source.background_transparency;
            ml.context.text_flow_direction = match source.drawing_direction {
                document::entities::mtext::DrawingDirection::LeftToRight => {
                    document::entities::multileader::FlowDirectionType::Horizontal
                }
                document::entities::mtext::DrawingDirection::TopToBottom => {
                    document::entities::multileader::FlowDirectionType::Vertical
                }
                document::entities::mtext::DrawingDirection::ByStyle => {
                    document::entities::multileader::FlowDirectionType::ByStyle
                }
            };
            let (attachment, alignment) = match source.attachment_point {
                document::entities::mtext::AttachmentPoint::TopCenter
                | document::entities::mtext::AttachmentPoint::MiddleCenter
                | document::entities::mtext::AttachmentPoint::BottomCenter => (
                    document::entities::multileader::TextAttachmentPointType::TopCenter,
                    document::entities::TextAlignmentType::Center,
                ),
                document::entities::mtext::AttachmentPoint::TopRight
                | document::entities::mtext::AttachmentPoint::MiddleRight
                | document::entities::mtext::AttachmentPoint::BottomRight => (
                    document::entities::multileader::TextAttachmentPointType::TopRight,
                    document::entities::TextAlignmentType::Right,
                ),
                _ => (
                    document::entities::multileader::TextAttachmentPointType::TopLeft,
                    document::entities::TextAlignmentType::Left,
                ),
            };
            ml.context.text_attachment_point = attachment;
            ml.text_alignment = alignment;
            ml.context.text_alignment = alignment;
            let style_handle = self
                .text_styles
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case(&source.style))
                .map(|(_, handle)| *handle);
            ml.text_style_handle = style_handle;
            ml.context.text_style_handle = style_handle;
        }
        if let Some(mark) = &self.mark {
            ml.common.extended_data.add_record(mark.clone());
        }
        // A block is placed and its attributes asked once the host has the
        // drawing at hand.
        if self.content_type == LeaderContentType::Block {
            if let Some(block_name) = self.block_name() {
                // Content first places the block's centre; otherwise the
                // landing ends at the block's edge.
                let centre = (self.order == CreationOrder::ContentFirst)
                    .then(|| v3(self.plane.to_local(self.verts[0])));
                self.pending = Some((ml, centre));
                if self.attrs_done {
                    return self.finish_block().map_or(CmdResult::Cancel, |v0| CmdResult::Edit(DocumentEdit::CommitAndExit(v0)));
                }
                self.step = Step::Attribute;
                return CmdResult::Request(HostRequest::AttreqNeeded { block_name });
            }
        }
        let entity = self
            .plane
            .place_entity(EntityType::MultiLeader(Box::new(ml)));
        if self.content_type == LeaderContentType::MText && self.text.is_empty() {
            CmdResult::Edit(DocumentEdit::CommitAndEditText(entity))
        } else {
            CmdResult::Edit(DocumentEdit::CommitAndExit(entity))
        }
    }

    fn constrained_point(&self, point: DVec3) -> DVec3 {
        let Some(previous) = self.verts.last().copied() else {
            return point;
        };
        let segment_index = self.verts.len() - 1;
        let constraint = match (self.order, segment_index) {
            (CreationOrder::LandingFirst, 0) => self.second_angle,
            (CreationOrder::LandingFirst, 1) => self.first_angle,
            (_, 0) => self.first_angle,
            (_, 1) => self.second_angle,
            _ => None,
        };
        let Some(angle) = constraint else {
            return point;
        };
        let previous_local = self.plane.to_local(previous);
        let point_local = self.plane.to_local(point);
        let delta = point_local - previous_local;
        let length = delta.truncate().length();
        if length <= 1.0e-12 {
            return point;
        }
        let candidates = [
            angle,
            -angle,
            std::f64::consts::PI - angle,
            angle - std::f64::consts::PI,
        ];
        let current = delta.y.atan2(delta.x);
        let chosen = candidates
            .into_iter()
            .min_by(|a, b| {
                angle_delta(current, *a)
                    .partial_cmp(&angle_delta(current, *b))
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .unwrap_or(angle);
        let local = DVec3::new(
            previous_local.x + length * chosen.cos(),
            previous_local.y + length * chosen.sin(),
            point_local.z,
        );
        self.plane.to_world(local)
    }
}

impl CadCommand for MLeaderCommand {
    fn name(&self) -> &'static str {
        "MLEADER"
    }

    fn has_first_point(&self) -> bool {
        !self.verts.is_empty()
    }

    fn set_working_plane(&mut self, plane: WorkingPlane) {
        self.plane = plane;
    }

    fn prompt(&self) -> String {
        use crate::entities::prompt_values;
        use crate::tr;
        // No angle constraint is the 0 choice.
        let angle = |a: Option<f64>| prompt_values::angle(a.unwrap_or(0.0));
        match self.step {
            Step::Options => {
                let default = match self.last_option {
                    MlOption::LeaderType => tr!("mleader-prompt", "opt-leader-type"),
                    MlOption::Landing => tr!("mleader-prompt", "opt-landing"),
                    MlOption::ContentType => tr!("mleader-prompt", "opt-content-type"),
                    MlOption::MaxPoints => tr!("mleader-prompt", "opt-maxpoints"),
                    MlOption::FirstAngle => tr!("mleader-prompt", "opt-first-angle"),
                    MlOption::SecondAngle => tr!("mleader-prompt", "opt-second-angle"),
                    MlOption::Layer => tr!("mleader-prompt", "opt-layer"),
                    MlOption::Exit => tr!("mleader-prompt", "opt-exit"),
                };
                tr!("mleader-prompt", "options", default = default)
            }
            Step::LeaderType => {
                let current = match self.path_type {
                    MultiLeaderPathType::Spline => tr!("mleader-prompt", "spline"),
                    MultiLeaderPathType::Invisible => tr!("mleader-prompt", "none"),
                    _ => tr!("mleader-prompt", "straight"),
                };
                tr!("mleader-prompt", "leader-type", current = current)
            }
            Step::Landing => {
                let current = if self.enable_landing {
                    tr!("mleader-prompt", "yes")
                } else {
                    tr!("mleader-prompt", "no")
                };
                tr!("mleader-prompt", "use-landing", current = current)
            }
            Step::LandingLength => {
                tr!(
                    "mleader-prompt",
                    "landing-distance",
                    current = prompt_values::length(self.landing_length)
                )
            }
            Step::ContentType => {
                let current = match self.content_type {
                    LeaderContentType::Block => tr!("mleader-prompt", "block"),
                    LeaderContentType::None => tr!("mleader-prompt", "none"),
                    _ => tr!("mleader-prompt", "mtext"),
                };
                tr!("mleader-prompt", "content-type", current = current)
            }
            Step::MaxPoints => {
                tr!(
                    "mleader-prompt",
                    "max-points",
                    current = self.max_points.to_string()
                )
            }
            Step::FirstAngle => {
                tr!(
                    "mleader-prompt",
                    "first-angle",
                    current = angle(self.first_angle)
                )
            }
            Step::SecondAngle => {
                tr!(
                    "mleader-prompt",
                    "second-angle",
                    current = angle(self.second_angle)
                )
            }
            Step::Layer => {
                let current = if self.layer.is_empty() {
                    tr!("mleader-cmd", "use-current")
                } else {
                    self.layer.clone()
                };
                tr!("mleader-cmd", "layer", current = current)
            }
            Step::PreEnterText => t!("MLEADER  Enter text:").into_owned(),
            Step::SelectMText => t!("MLEADER  Select an MText object:").into_owned(),
            Step::BlockSource => tr!("mleader-prompt", "block-name"),
            Step::PickPoints if self.verts.is_empty() => {
                let text = !self.text.is_empty();
                match (self.order, text) {
                    (CreationOrder::ArrowFirst, false) => tr!("mleader-prompt", "arrow-first"),
                    (CreationOrder::ArrowFirst, true) => {
                        tr!("mleader-prompt", "arrow-first-text")
                    }
                    (CreationOrder::LandingFirst, false) => {
                        tr!("mleader-prompt", "landing-first")
                    }
                    (CreationOrder::LandingFirst, true) => {
                        tr!("mleader-prompt", "landing-first-text")
                    }
                    (CreationOrder::ContentFirst, _)
                        if self.content_type == LeaderContentType::Block =>
                    {
                        tr!("mleader-prompt", "content-first-block")
                    }
                    (CreationOrder::ContentFirst, false) => {
                        tr!("mleader-prompt", "content-first")
                    }
                    (CreationOrder::ContentFirst, true) => {
                        tr!("mleader-prompt", "content-first-text")
                    }
                }
            }
            Step::PickPoints if self.order == CreationOrder::ContentFirst => {
                if self.box_width.is_none() && self.content_type != LeaderContentType::Block {
                    tr!("mleader-prompt", "opposite-corner")
                } else {
                    tr!("mleader-prompt", "arrowhead")
                }
            }
            Step::PickPoints if self.verts.len() + 1 >= self.point_limit() => {
                if self.order == CreationOrder::LandingFirst {
                    tr!("mleader-prompt", "arrowhead")
                } else {
                    tr!("mleader-prompt", "landing")
                }
            }
            Step::PickPoints => tr!("mleader-prompt", "next-point"),
            Step::Attribute => {
                let Some(ad) = self.attributes.get(self.attribute_index) else {
                    return String::new();
                };
                let prompt = if ad.prompt.is_empty() {
                    ad.tag.as_str()
                } else {
                    ad.prompt.as_str()
                };
                if ad.default_value.is_empty() {
                    format!("{prompt}:")
                } else {
                    format!("{prompt} <{}>:", ad.default_value)
                }
            }
        }
    }

    fn options(&self) -> Vec<CmdOption> {
        let keys = |list: &[(&str, &str)]| {
            list.iter()
                .map(|(label, key)| CmdOption::new(label, key))
                .collect::<Vec<_>>()
        };
        match self.step {
            Step::PickPoints if self.verts.is_empty() => {
                let mut list: Vec<(&str, &str)> = Vec::new();
                if self.text.is_empty() {
                    list.push(("pre enter Text", "T"));
                }
                match self.order {
                    CreationOrder::ArrowFirst => {
                        list.extend([("leader Landing first", "L"), ("Content first", "C")])
                    }
                    CreationOrder::LandingFirst => {
                        list.extend([("leader arrowHead first", "H"), ("Content first", "C")])
                    }
                    CreationOrder::ContentFirst
                        if self.content_type == LeaderContentType::Block =>
                    {
                        list.clear();
                        list.extend([("leader arrowHead first", "H"), ("leader Landing first", "L")])
                    }
                    CreationOrder::ContentFirst => list.extend([
                        ("select Mtext", "M"),
                        ("leader arrowHead first", "H"),
                        ("leader Landing first", "L"),
                    ]),
                }
                list.push(("Options", "O"));
                keys(&list)
            }
            Step::Options => keys(&[
                ("Leader type", "L"),
                ("leader lAnding", "A"),
                ("Content type", "C"),
                ("Maxpoints", "M"),
                ("First angle", "F"),
                ("Second angle", "S"),
                ("laYer", "Y"),
                ("eXit options", "X"),
            ]),
            Step::LeaderType => keys(&[("Straight", "S"), ("sPline", "P"), ("None", "N")]),
            Step::Landing => keys(&[("Yes", "Y"), ("No", "N")]),
            Step::ContentType => keys(&[("Block", "B"), ("Mtext", "M"), ("None", "N")]),
            Step::BlockSource => self
                .block_sources
                .iter()
                .map(|(name, _)| CmdOption::new(name, name))
                .collect(),
            Step::Layer => [CmdOption::new("?", "?"), CmdOption::new("eXit", "X")]
                .into_iter()
                .chain(self.layers.iter().map(|name| CmdOption::new(name, name)))
                .collect(),
            _ => Vec::new(),
        }
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        if self.step != Step::PickPoints {
            return CmdResult::NeedPoint;
        }
        let block = self.content_type == LeaderContentType::Block;
        // Content first with a block: its centre, then its attribute values,
        // then the arrowhead.
        if self.order == CreationOrder::ContentFirst && block && self.verts.is_empty() {
            self.verts.push(pt);
            if let Some(block_name) = self.block_name() {
                self.step = Step::Attribute;
                return CmdResult::Request(HostRequest::AttreqNeeded { block_name });
            }
            return CmdResult::NeedPoint;
        }
        // Content first: the text box's two corners, then the arrowhead.
        if self.order == CreationOrder::ContentFirst
            && !block
            && self.verts.len() == 1
            && self.box_width.is_none()
        {
            let first = self.plane.to_local(self.verts[0]);
            let other = self.plane.to_local(pt);
            self.box_width = Some((other.x - first.x).abs());
            // The text sits at the box's top-left corner.
            self.verts[0] = self.plane.to_world(DVec3::new(
                first.x.min(other.x),
                first.y.max(other.y),
                first.z,
            ));
            return CmdResult::NeedPoint;
        }
        self.verts.push(self.constrained_point(pt));

        if self.verts.len() < self.point_limit() {
            return CmdResult::NeedPoint;
        }
        self.finish()
    }

    fn on_enter(&mut self) -> CmdResult {
        match self.step {
            Step::Options => {
                let option = self.last_option;
                self.choose_option(option);
                CmdResult::NeedPoint
            }
            Step::LeaderType
            | Step::Landing
            | Step::LandingLength
            | Step::ContentType
            | Step::MaxPoints
            | Step::FirstAngle
            | Step::SecondAngle
            | Step::Layer => {
                self.step = Step::Options;
                CmdResult::NeedPoint
            }
            Step::BlockSource => {
                CmdResult::ReportError(crate::tr!("mleader-prompt", "invalid-input"))
            }
            Step::PreEnterText | Step::SelectMText => {
                self.step = Step::PickPoints;
                CmdResult::NeedPoint
            }
            Step::PickPoints if self.verts.is_empty() => {
                self.step = Step::Options;
                CmdResult::NeedPoint
            }
            Step::PickPoints if self.verts.len() >= 2 => self.finish(),
            Step::PickPoints => CmdResult::Cancel,
            Step::Attribute => self.accept_attribute(""),
        }
    }

    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn on_mouse_move(&mut self, pt: DVec3) -> Option<WireModel> {
        if self.step != Step::PickPoints || self.verts.is_empty() {
            return None;
        }
        if self.order == CreationOrder::ContentFirst
            && self.box_width.is_none()
            && self.content_type != LeaderContentType::Block
        {
            // The text box being spanned.
            let a = self.plane.to_local(self.verts[0]);
            let b = self.plane.to_local(pt);
            let corners = [
                DVec3::new(a.x, a.y, a.z),
                DVec3::new(b.x, a.y, a.z),
                DVec3::new(b.x, b.y, a.z),
                DVec3::new(a.x, b.y, a.z),
                DVec3::new(a.x, a.y, a.z),
            ];
            let mut preview = preview_wire(&[], 0.0);
            preview.points = corners
                .iter()
                .map(|p| self.plane.to_world(*p).as_vec3().to_array())
                .collect();
            return Some(preview);
        }
        // Preview / rubber-band is GPU screen-space: downcast to f32 here.
        let mut local_points: Vec<DVec3> = self
            .verts
            .iter()
            .map(|point| self.plane.to_local(*point))
            .collect();
        local_points.push(self.plane.to_local(self.constrained_point(pt)));
        let mut pts: Vec<Vec3> = match self.order {
            CreationOrder::ArrowFirst => local_points,
            CreationOrder::LandingFirst => {
                local_points.reverse();
                local_points
            }
            CreationOrder::ContentFirst => {
                let content = local_points[0];
                let arrow = *local_points.last().unwrap_or(&content);
                let sign = if content.x >= arrow.x { 1.0 } else { -1.0 };
                let elbow = DVec3::new(
                    content.x - sign * self.landing_length * self.display_scale,
                    content.y,
                    content.z,
                );
                vec![arrow, elbow]
            }
        }
        .into_iter()
        .map(DVec3::as_vec3)
        .collect();
        // The landing the finished leader ends in, on the side it points to.
        if let (Some(arrow), Some(elbow)) = (pts.first().copied(), pts.last().copied()) {
            let length = (self.landing_length * self.display_scale) as f32;
            if self.enable_landing && length > 0.0 {
                let sign = if elbow.x >= arrow.x { 1.0 } else { -1.0 };
                pts.push(elbow + Vec3::X * (sign * length));
            }
        }
        let arrow_size = self
            .style
            .as_ref()
            .map_or(2.5, |style| style.arrowhead_size)
            * self.display_scale;
        let mut preview = preview_wire(&pts, arrow_size as f32);
        preview.points = preview
            .points
            .iter()
            .map(|point| {
                if point[0].is_nan() {
                    *point
                } else {
                    self.plane
                        .to_world(Vec3::from_array(*point).as_dvec3())
                        .as_vec3()
                        .to_array()
                }
            })
            .collect();
        Some(preview)
    }

    fn input_kind(&self) -> InputKind {
        if matches!(self.step, Step::Layer | Step::PreEnterText | Step::Attribute) {
            InputKind::FreeText
        } else if matches!(self.step, Step::PickPoints | Step::SelectMText) {
            InputKind::Point
        } else {
            InputKind::SingleToken
        }
    }

    fn point_step_accepts_keywords(&self) -> bool {
        matches!(self.step, Step::PickPoints | Step::Layer)
    }

    fn on_text_input(&mut self, input: &str) -> Option<CmdResult> {
        if self.step == Step::Attribute {
            return Some(self.accept_attribute(input));
        }
        let text = input.trim();
        let upper = text.to_ascii_uppercase();
        let upper = upper.trim_start_matches('_');
        let invalid_keyword = || {
            Some(CmdResult::ReportError(
                t!("Invalid option keyword.").into_owned(),
            ))
        };
        let invalid_input = || {
            Some(CmdResult::ReportError(crate::tr!(
                "mleader-prompt",
                "invalid-input"
            )))
        };
        match self.step {
            Step::PickPoints if self.verts.is_empty() => {
                let order = match (upper, self.order) {
                    ("T" | "TEXT" | "PRE ENTER TEXT", _) if self.text.is_empty() => {
                        self.step = Step::PreEnterText;
                        return Some(CmdResult::NeedPoint);
                    }
                    ("O" | "OPTIONS", _) => {
                        self.step = Step::Options;
                        return Some(CmdResult::NeedPoint);
                    }
                    ("M" | "MTEXT" | "SELECT MTEXT", CreationOrder::ContentFirst) => {
                        self.step = Step::SelectMText;
                        return Some(CmdResult::NeedPoint);
                    }
                    ("H" | "ARROWHEAD" | "LEADER ARROWHEAD FIRST", order)
                        if order != CreationOrder::ArrowFirst =>
                    {
                        CreationOrder::ArrowFirst
                    }
                    ("L" | "LANDING" | "LEADER LANDING FIRST", order)
                        if order != CreationOrder::LandingFirst =>
                    {
                        CreationOrder::LandingFirst
                    }
                    ("C" | "CONTENT" | "CONTENT FIRST", order)
                        if order != CreationOrder::ContentFirst =>
                    {
                        CreationOrder::ContentFirst
                    }
                    _ => return None,
                };
                self.order = order;
                LAST_ORDER.set(order as u8);
            }
            Step::Options => {
                let option = match upper {
                    "L" | "LEADER TYPE" => MlOption::LeaderType,
                    "A" | "LANDING" | "LEADER LANDING" => MlOption::Landing,
                    "C" | "CONTENT TYPE" => MlOption::ContentType,
                    "M" | "MAXPOINTS" => MlOption::MaxPoints,
                    "F" | "FIRST ANGLE" => MlOption::FirstAngle,
                    "S" | "SECOND ANGLE" => MlOption::SecondAngle,
                    "Y" | "LAYER" => MlOption::Layer,
                    "X" | "EXIT" | "EXIT OPTIONS" => MlOption::Exit,
                    _ => return invalid_keyword(),
                };
                self.choose_option(option);
            }
            Step::LeaderType => {
                self.path_type = match upper {
                    "S" | "STRAIGHT" => MultiLeaderPathType::StraightLineSegments,
                    "P" | "SPLINE" => MultiLeaderPathType::Spline,
                    "N" | "NONE" => MultiLeaderPathType::Invisible,
                    _ => return invalid_keyword(),
                };
                self.step = Step::Options;
            }
            Step::Landing => match upper {
                "Y" | "YES" => {
                    self.enable_landing = true;
                    self.step = Step::LandingLength;
                }
                "N" | "NO" => {
                    self.enable_landing = false;
                    self.step = Step::Options;
                }
                _ => return invalid_keyword(),
            },
            Step::LandingLength => {
                let Some(value) = crate::entities::common::parse_typed_length(text) else {
                    return invalid_input();
                };
                if value < 0.0 {
                    return invalid_input();
                }
                self.landing_length = value;
                self.step = Step::Options;
            }
            Step::ContentType => {
                self.content_type = match upper {
                    "B" | "BLOCK" => LeaderContentType::Block,
                    "M" | "MTEXT" => LeaderContentType::MText,
                    "N" | "NONE" => LeaderContentType::None,
                    _ => return invalid_keyword(),
                };
                self.step = if self.content_type == LeaderContentType::Block {
                    Step::BlockSource
                } else {
                    Step::Options
                };
            }
            Step::MaxPoints => {
                // 0 leaves the count open (Enter ends the leader).
                let Some(value) = crate::entities::entry::parse_entry(
                    text,
                    crate::entities::entry::EntryKind::Count,
                )
                .ok()
                .filter(|v| *v == 0.0 || *v >= 2.0)
                .map(|v| v as usize) else {
                    return invalid_input();
                };
                self.max_points = value;
                self.step = Step::Options;
            }
            Step::FirstAngle | Step::SecondAngle => {
                // One of the offered angles, typed in any angle unit (`50g`):
                // the conversion can miss the choice by a rounding step.
                let Some(degrees) = crate::entities::common::parse_typed_angle(text)
                    .map(f64::to_degrees)
                    .and_then(|typed| {
                        [0.0, 15.0, 30.0, 45.0, 60.0, 90.0, 180.0]
                            .into_iter()
                            .find(|choice: &f64| (choice - typed).abs() < 1e-9)
                    })
                else {
                    return Some(CmdResult::ReportError(crate::tr!(
                        "mleader-prompt",
                        "invalid-angle"
                    )));
                };
                let angle = (degrees != 0.0).then(|| degrees.to_radians());
                if self.step == Step::FirstAngle {
                    self.first_angle = angle;
                } else {
                    self.second_angle = angle;
                }
                self.step = Step::Options;
            }
            Step::Layer => match upper {
                "" => return None,
                "X" | "EXIT" => self.step = Step::Options,
                "?" => {
                    return Some(CmdResult::ReportMeasurement(self.layers.join("\n")));
                }
                "." => self.set_layer(""),
                _ => self.set_layer(text.trim_matches('"')),
            },
            Step::PreEnterText => {
                self.text = input.to_string();
                self.content_type = LeaderContentType::MText;
                self.step = Step::PickPoints;
            }
            Step::SelectMText => return None,
            Step::BlockSource => {
                let Some((_, handle)) = self
                    .block_sources
                    .iter()
                    .find(|(name, _)| name.eq_ignore_ascii_case(text))
                else {
                    return invalid_input();
                };
                self.block_handle = Some(*handle);
                self.content_type = LeaderContentType::Block;
                self.step = Step::Options;
            }
            Step::PickPoints | Step::Attribute => return None,
        }
        Some(CmdResult::NeedPoint)
    }

    fn needs_entity_pick(&self) -> bool {
        matches!(self.step, Step::SelectMText | Step::Layer)
    }

    fn prompt_heading(&self) -> Option<String> {
        let first = self
            .attributes
            .iter()
            .position(|ad| !ad.flags.constant && !ad.flags.preset);
        (self.step == Step::Attribute && first == Some(self.attribute_index))
            .then(|| "Enter attribute values".to_string())
    }

    fn drawing_variable_update(&self) -> Option<(&'static str, String)> {
        self.layer_set.then(|| {
            let value = if self.layer.is_empty() {
                "."
            } else {
                &self.layer
            };
            ("MLEADERLAYER", value.to_string())
        })
    }

    fn on_entity_pick(&mut self, _handle: document::Handle, _point: DVec3) -> CmdResult {
        if self.step == Step::Layer {
            // A picked object lends its layer.
            if let Some(entity) = self.picked_entity.take() {
                let layer = entity.as_entity().layer().to_string();
                self.set_layer(&layer);
            }
            return CmdResult::NeedPoint;
        }
        let Some(EntityType::MText(text)) = self.picked_entity.take() else {
            return CmdResult::NeedPoint;
        };
        self.verts.clear();
        self.verts.push(DVec3::new(
            text.insertion_point.x,
            text.insertion_point.y,
            text.insertion_point.z,
        ));
        self.text = text.value.clone();
        self.selected_mtext = Some(*text);
        self.content_type = LeaderContentType::MText;
        self.order = CreationOrder::ContentFirst;
        self.step = Step::PickPoints;
        CmdResult::NeedPoint
    }

    fn attribute_request(&self) -> Option<&dyn crate::command::AttributeRequest> {
        Some(self)
    }

    fn attribute_request_mut(&mut self) -> Option<&mut dyn crate::command::AttributeRequest> {
        Some(self)
    }

    fn pick_injection(&self) -> Option<&dyn crate::command::PickInjection> {
        Some(self)
    }

    fn pick_injection_mut(&mut self) -> Option<&mut dyn crate::command::PickInjection> {
        Some(self)
    }

    fn point_step_details(&self) -> Option<&dyn crate::command::PointStepDetails> {
        Some(self)
    }
}

impl crate::command::PointStepDetails for MLeaderCommand {
    /// The leader points refuse with "Invalid Input."; content first's text
    /// corner is a plain keyword point prompt (measured).
    fn point_rejection(&self) -> Option<String> {
        let text_corner = self.order == CreationOrder::ContentFirst && self.verts.is_empty();
        (!text_corner).then(|| crate::tr!("mleader-prompt", "invalid-input"))
    }
}

impl crate::command::PickInjection for MLeaderCommand {
    fn inject_before_entity_pick(&self) -> bool {
        true
    }
    fn inject_picked_entity(&mut self, entity: EntityType) {
        self.picked_entity = Some(entity);
    }
}

impl crate::command::AttributeRequest for MLeaderCommand {
    fn attreq_set_document(&mut self, document: &document::Document) {
        let record = self.block_handle.and_then(|handle| {
            document
                .block_records
                .iter()
                .find(|record| record.handle == handle)
        });
        self.block_geom = record.map(|record| {
            (
                crate::entities::multileader::block_content_bounds(document, record),
                record.base_point,
            )
        });
    }
    fn attreq_set_attdefs(&mut self, attdefs: Vec<AttributeDefinition>) -> Option<EntityType> {
        self.attributes = attdefs;
        self.attribute_values.clear();
        self.attribute_index = 0;
        self.advance_attributes()
    }
    fn attreq_cancel_keeps_defaults(&self) -> bool {
        true
    }
    fn attreq_take_insert(&mut self) -> Option<EntityType> {
        self.advance_attributes()
    }
}

impl MLeaderCommand {
    fn block_name(&self) -> Option<String> {
        let handle = self.block_handle?;
        self.block_sources
            .iter()
            .find(|(_, h)| *h == handle)
            .map(|(name, _)| name.clone())
    }

    fn accept_attribute(&mut self, text: &str) -> CmdResult {
        let Some(ad) = self.attributes.get(self.attribute_index) else {
            return CmdResult::Cancel;
        };
        let value = if text.trim().is_empty() {
            ad.default_value.clone()
        } else {
            text.trim().to_string()
        };
        self.attribute_values.push((self.attribute_index, value));
        self.attribute_index += 1;
        match self.advance_attributes() {
            Some(entity) => CmdResult::Edit(DocumentEdit::CommitAndExit(entity)),
            None => CmdResult::NeedPoint,
        }
    }

    /// Constant and preset definitions keep their own value; stop at the next
    /// one to ask, or finish when none is left.
    // ponytail: no Verify pass (INSERT asks verified values twice); add it
    // once the leader's attribute prompts are measured.
    fn advance_attributes(&mut self) -> Option<EntityType> {
        while let Some(ad) = self.attributes.get(self.attribute_index) {
            if !ad.flags.constant && !ad.flags.preset {
                return None;
            }
            self.attribute_values
                .push((self.attribute_index, ad.default_value.clone()));
            self.attribute_index += 1;
        }
        if self.pending.is_none() {
            // Content first: the arrowhead is still to come.
            self.attrs_done = true;
            self.step = Step::PickPoints;
            return None;
        }
        self.finish_block()
    }

    fn finish_block(&mut self) -> Option<EntityType> {
        let (mut ml, centre) = self.pending.take()?;
        if let Some((bounds, base)) = self.block_geom {
            place_block_content(&mut ml, centre, bounds, base);
        }
        ml.block_attributes = self
            .attribute_values
            .iter()
            .filter_map(|(index, text)| {
                let ad = self.attributes.get(*index)?;
                Some(document::entities::BlockAttribute {
                    attribute_definition_handle: Some(ad.common.handle),
                    // The definitions are counted from 1.
                    index: *index as i16 + 1,
                    width: 0.0,
                    text: text.clone(),
                })
            })
            .collect();
        Some(
            self.plane
                .place_entity(EntityType::MultiLeader(Box::new(ml))),
        )
    }
}

/// The block's edge facing the arrow sits at the landing's end. Given a
/// `centre` (content first: the block's centre, or its insertion point by an
/// insertion-point style), the landing is drawn back from that edge toward
/// the arrow; otherwise the block follows the landing.
fn place_block_content(
    ml: &mut MultiLeader,
    centre: Option<Vector3>,
    bounds: Option<[f64; 4]>,
    base: Vector3,
) {
    use document::entities::BlockContentConnectionType;
    let Some(root) = ml.context.leader_roots.first() else {
        return;
    };
    let dir = root.direction;
    // The block sits at the landing's end, drawn or not.
    let landing = root.landing_distance;
    let factor = if ml.context.scale_factor.abs() > 1.0e-12 {
        ml.context.scale_factor
    } else {
        1.0
    };
    let (sx, sy) = (ml.block_scale.x * factor, ml.block_scale.y * factor);
    let (sin, cos) = ml.block_rotation.sin_cos();
    let rotate = |x: f64, y: f64| (x * sx * cos - y * sy * sin, x * sx * sin + y * sy * cos);
    let [min_x, min_y, max_x, max_y] = bounds.unwrap_or([base.x, base.y, base.x, base.y]);
    let pivot = if ml.block_connection_type == BlockContentConnectionType::BlockExtents {
        ((min_x + max_x) * 0.5, (min_y + max_y) * 0.5)
    } else {
        (base.x, base.y)
    };
    // The edge facing the arrow: the landing points into the block.
    let from_left = dir.x * cos + dir.y * sin >= 0.0;
    let edge = (if from_left { min_x } else { max_x }, (min_y + max_y) * 0.5);
    let (ex, ey) = rotate(edge.0 - pivot.0, edge.1 - pivot.1);
    let (ix, iy) = rotate(pivot.0 - base.x, pivot.1 - base.y);
    let click = match centre {
        Some(c) => {
            let content_base = Vector3::new(c.x + ex, c.y + ey, c.z);
            ml.context.content_base_point = content_base;
            // The picked point is also the content's base point (group 110).
            ml.context.base_point = c;
            if let Some(root) = ml.context.leader_roots.first_mut() {
                root.connection_point = Vector3::new(
                    content_base.x - dir.x * landing,
                    content_base.y - dir.y * landing,
                    content_base.z,
                );
            }
            c
        }
        None => {
            let b = ml.context.content_base_point;
            Vector3::new(b.x - ex, b.y - ey, b.z)
        }
    };
    // The stored location is the block's insertion point.
    ml.context.block_content_location = Vector3::new(click.x - ix, click.y - iy, click.z);
}

// ── Helpers ─────────────────────────────────────────────────────────────────

fn v3(p: DVec3) -> Vector3 {
    Vector3::new(p.x, p.y, p.z)
}

pub fn build_mleader(
    text: &str,
    verts: &[DVec3],
    content_point: Option<DVec3>,
    ucs: Mat4,
    style: Option<&document::objects::MultiLeaderStyle>,
    display_scale: f64,
) -> MultiLeader {
    // First point is the arrow, last point is the elbow. Intermediate points
    // are leader vertices governed by the configured maximum-point count.
    let arrow_pt = verts[0];
    let elbow_pt = *verts.last().unwrap_or(&verts[0]);

    let elbow_v3 = v3(elbow_pt);

    let leader_vertices = verts[..verts.len().saturating_sub(1)]
        .iter()
        .copied()
        .map(v3)
        .collect();
    let mut ml = MultiLeader::with_text(text, elbow_v3, leader_vertices);
    ml.context.word_break = false;
    if let Some(style) = style {
        crate::scene::annotative::apply_mleader_style(&mut ml, style);
    } else {
        ml.text_height = 2.5;
        ml.context.text_height = 2.5;
        ml.arrowhead_size = 2.5;
        ml.context.arrowhead_size = 2.5;
        ml.dogleg_length = 2.5;
    }

    let landing_distance = ml.dogleg_length * display_scale;
    let landing_gap = ml.context.landing_gap * display_scale;
    ml.context.scale_factor = display_scale;
    ml.context.text_height = ml.text_height * display_scale;
    ml.context.arrowhead_size = ml.arrowhead_size * display_scale;
    ml.context.landing_gap = landing_gap;
    // Align the landing and text with the active UCS X axis.
    let ux = ucs.transform_vector3(Vec3::X).normalize_or(Vec3::X);
    // Which side of the leader the text sits on, measured along the UCS X axis.
    let to_right = (elbow_pt - arrow_pt).dot(ux.as_dvec3()) >= 0.0;
    let sign = if to_right { 1.0 } else { -1.0 };
    let landing = ux * (sign as f32);
    crate::entities::multileader::set_mleader_text_side(&mut ml, to_right);

    ml.context.text_rotation = (ux.y as f64).atan2(ux.x as f64);
    ml.context.text_direction = Vector3::new(ux.x as f64, ux.y as f64, 0.0);

    if let Some(root) = ml.context.leader_roots.first_mut() {
        root.direction = Vector3::new(landing.x as f64, landing.y as f64, 0.0);

        root.connection_point = elbow_v3;
        root.landing_distance = landing_distance;
    }

    // Place text beyond the landing and gap.
    let off = landing * (landing_distance + landing_gap) as f32;

    let mut text_location = content_point.map(v3).unwrap_or_else(|| {
        Vector3::new(
            elbow_v3.x + off.x as f64,
            elbow_v3.y + off.y as f64,
            elbow_v3.z,
        )
    });
    // The text location is the text's top-left corner; level text sits so
    // its attachment line meets the landing. A content-first box gives that
    // corner, so the landing comes to it, one landing and gap away.
    let level = ux.y.abs() < 1.0e-6 && ux.x > 0.0;
    let top = if level {
        crate::entities::multileader::text_top_offset(&ml)
    } else {
        0.0
    };
    if content_point.is_some() {
        if let Some(root) = ml.context.leader_roots.first_mut() {
            root.connection_point.x =
                text_location.x - sign * (landing_distance + landing_gap) * f64::from(ux.x);
            root.connection_point.y = text_location.y - top;
        }
    } else {
        text_location.y += top;
    }
    // The content base is the landing's end.
    let base = ml
        .context
        .leader_roots
        .first()
        .map_or(text_location, |root| {
            Vector3::new(
                root.connection_point.x + root.direction.x * landing_distance,
                root.connection_point.y + root.direction.y * landing_distance,
                root.connection_point.z,
            )
        });

    ml.context.text_location = text_location;
    ml.context.content_base_point = base;

    ml
}

/// A balloon: `text` in the predefined circle `block` (its handle, and its
/// attribute's), at a text `height`, with a straight leader from the circle
/// to the arrow at `at`.
pub fn build_balloon(
    text: &str,
    at: DVec3,
    centre: DVec3,
    height: f64,
    (block, tag): (document::Handle, Option<document::Handle>),
    style: Option<&document::objects::MultiLeaderStyle>,
) -> MultiLeader {
    // The predefined tags hold a text 0.09375 high in a circle of 0.125.
    let scale = height / 0.09375;
    // A block's leader ends at the middle of its side facing the arrow.
    let side = if at.x > centre.x { DVec3::X } else { DVec3::NEG_X };
    let rim = centre + side * (0.125 * scale);
    let mut ml = build_mleader("", &[at, rim], None, Mat4::IDENTITY, style, 1.0);
    ml.content_type = LeaderContentType::Block;
    ml.block_content_handle = Some(block);
    ml.block_scale = Vector3::new(scale, scale, scale);
    ml.block_rotation = 0.0;
    ml.block_connection_type = document::entities::BlockContentConnectionType::BlockExtents;
    ml.enable_landing = false;
    ml.enable_dogleg = false;
    ml.arrowhead_size = height;
    ml.context.arrowhead_size = height;
    ml.context.landing_gap = 0.0;
    ml.context.content_base_point = v3(rim);
    if let Some(root) = ml.context.leader_roots.first_mut() {
        root.connection_point = v3(rim);
        root.direction = v3(-side);
        root.landing_distance = 0.0;
    }
    normalize_content_context(&mut ml);
    ml.context.base_point = v3(centre);
    ml.context.block_content_location = v3(centre);
    ml.block_attributes = vec![document::entities::BlockAttribute {
        attribute_definition_handle: tag,
        index: 1,
        width: 0.0,
        text: text.to_string(),
    }];
    ml
}

fn normalize_content_context(ml: &mut MultiLeader) {
    match ml.content_type {
        LeaderContentType::MText => {
            ml.context.has_text_contents = true;
            ml.context.has_block_contents = false;
        }
        LeaderContentType::Block => {
            ml.context.has_text_contents = false;
            ml.context.has_block_contents = ml.block_content_handle.is_some();
            ml.context.block_content_handle = ml.block_content_handle;
            ml.context.block_content_location = ml.context.content_base_point;
            ml.context.block_content_scale = ml.block_scale;
            ml.context.block_rotation = ml.block_rotation;
            ml.context.block_content_color = ml.block_content_color;
            ml.context.block_connection_type = ml.block_connection_type;
        }
        _ => {
            ml.context.has_text_contents = false;
            ml.context.has_block_contents = false;
        }
    }
}

fn angle_delta(a: f64, b: f64) -> f64 {
    let two_pi = std::f64::consts::TAU;
    ((a - b + std::f64::consts::PI).rem_euclid(two_pi) - std::f64::consts::PI).abs()
}

fn preview_wire(pts: &[Vec3], arrow_size: f32) -> WireModel {
    let mut points: Vec<[f32; 3]> = pts.iter().map(|p| [p.x, p.y, p.z]).collect();
    if pts.len() >= 2 {
        let [w1, w2] = arrowhead_wings(pts[0], pts[1], arrow_size);
        points.push([f32::NAN; 3]);
        points.push([w1.x, w1.y, w1.z]);
        points.push([pts[0].x, pts[0].y, pts[0].z]);
        points.push([w2.x, w2.y, w2.z]);
    }
    WireModel {
        bg_adapt: None,
        point_marker: None,
        world_width: 0.0,
        display_visible: true,
        snap_only: false,
        plot_visible: true,
        fill_is_3d: false,
        fill_is_2d_solid: false,
        render_instance: None,
        dash_from_start: false,
        name: "mleader_preview".into(),
        color: WireModel::CYAN,
        selected: false,
        line_weight_px: 1.0,
        aci: 0,
        aabb: WireModel::UNBOUNDED_AABB,
        plinegen: true,
        geom: std::sync::Arc::new(crate::scene::WireGeom {
            points: points.into(),
            points_low: Default::default(),
            key_vertices: vec![],
            ..Default::default()
        }),
        ..Default::default()
    }
}

fn arrowhead_wings(tip: Vec3, next: Vec3, size: f32) -> [Vec3; 2] {
    let d = next - tip;
    let len = (d.x * d.x + d.y * d.y).sqrt().max(1e-9);
    let (dx, dy) = (d.x / len, d.y / len);
    let angle = std::f32::consts::PI / 6.0;
    let (s, c) = angle.sin_cos();
    [
        Vec3::new(
            tip.x + (dx * c - dy * s) * size,
            tip.y + (dx * s + dy * c) * size,
            tip.z,
        ),
        Vec3::new(
            tip.x + (dx * c + dy * s) * size,
            tip.y + (-dx * s + dy * c) * size,
            tip.z,
        ),
    ]
}

// ── Autocomplete registry ─────────────────────────────────
inventory::submit!(crate::command::CommandRegistration {
    names: &["MLEADER"]
}); // MLeaderCommand

#[cfg(test)]
mod typed_unit_tests {
    use super::*;

    /// MLEADER reads its maximum points as a count and a constraint angle in
    /// any angle unit, snapped to the offered choice.
    #[test]
    fn mleader_reads_points_and_angles() {
        let mut command = MLeaderCommand::new();
        command.step = Step::MaxPoints;
        let _ = command.on_text_input("=2*2");
        assert_eq!(command.max_points, 4);
        command.step = Step::FirstAngle;
        let _ = command.on_text_input("50g");
        let first = command.first_angle.expect("45 degrees is offered");
        assert!((first - 45f64.to_radians()).abs() < 1e-12);
    }

    /// The preview ends in the landing the finished leader gets.
    #[test]
    fn the_preview_shows_the_landing() {
        let mut command = MLeaderCommand::new();
        command.landing_length = 8.0;
        let reach = |command: &mut MLeaderCommand, x: f64| {
            let preview = command.on_mouse_move(DVec3::new(x, 40.0, 0.0));
            preview.expect("a leader being drawn").points.to_vec()
        };
        for (order, first, cursor, end) in [
            (CreationOrder::ArrowFirst, 10.0, 60.0, 68.0),
            (CreationOrder::ArrowFirst, 100.0, 60.0, 52.0),
            (CreationOrder::LandingFirst, 60.0, 10.0, 68.0),
        ] {
            command.order = order;
            command.verts = vec![DVec3::new(first, 40.0, 0.0)];
            let points = reach(&mut command, cursor);
            assert!(
                points.iter().any(|p| (p[0] - end).abs() < 1e-4 && (p[1] - 40.0).abs() < 1e-4),
                "{first} to {cursor} ends at {end}: {points:?}"
            );
            command.enable_landing = false;
            assert!(!reach(&mut command, cursor).iter().any(|p| (p[0] - end).abs() < 1.0));
            command.enable_landing = true;
        }
    }

    /// A label made from a paragraph reads the way the paragraph does, also in a
    /// turned UCS and in an elevation.
    #[test]
    fn a_label_reads_as_the_paragraph_it_is_made_from() {
        for (x, y) in [
            (DVec3::X, DVec3::Y),
            (DVec3::new(0.6, 0.8, 0.0), DVec3::new(-0.8, 0.6, 0.0)),
            (DVec3::NEG_Y, DVec3::Z),
        ] {
            let plane = WorkingPlane::new(DVec3::new(5.0, 7.0, 2.0), x, y);
            let at = |x, y| plane.to_world(DVec3::new(x, y, 0.0));
            let mut text = document::entities::MText::with_value("NOTE", v3(at(20.0, 10.0)));
            text.normal = v3(plane.z);
            text.rotation = x.y.atan2(x.x);
            text.dwg_x_direction = Some(v3(x));
            let mut command = MLeaderCommand::new();
            command.set_working_plane(plane);
            command.picked_entity = Some(EntityType::MText(Box::new(text)));
            let _ = command.on_entity_pick(document::Handle::NULL, DVec3::ZERO);
            command.verts.push(at(0.0, 0.0));
            let CmdResult::Edit(DocumentEdit::CommitAndExit(label)) = command.finish() else {
                panic!("a label");
            };
            let EntityType::MultiLeader(ml) = label else {
                panic!("a label");
            };
            let reads = ml.context.text_direction;
            assert!((reads - v3(x)).length() < 1e-9, "{reads:?} is not {x}");
        }
    }
}

#[cfg(test)]
#[path = "mleader_cmd_prompt_units_tests.rs"]
mod mleader_cmd_prompt_units_tests;
