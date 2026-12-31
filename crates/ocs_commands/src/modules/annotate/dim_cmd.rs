// DIM — one command for most dimension types. At its main prompt a picked
// line gives a linear (or aligned) dimension, a circle a diameter, an arc a
// radius; a point starts a dimension between two points. The options run
// the other kinds. Each dimension is made by the matching dimension command
// running inside DIM; after it DIM asks again until Enter. POWERDIM is this
// command with what `powerdim::Power` adds.

use document::{EntityType, Handle};
use glam::DVec3;

use crate::command::{
    CadCommand, CmdOption, CmdResult, DimensionPreview, DynSpec, InputKind, WorkingPlane,
};
use crate::modules::annotate::aligned_dim::AlignedDimensionCommand;
use crate::modules::annotate::angular_dim::AngularDimensionCommand;
use crate::modules::annotate::arc_length_dim::ArcLengthDimensionCommand;
use crate::modules::annotate::linear_dim::{dimension_source_points, LinearDimensionCommand};
use crate::modules::annotate::ordinate_dim::OrdinateDimCommand;
use crate::modules::annotate::powerdim::{DimensionLine, Power};
use crate::modules::annotate::radius_dim::RadialDimensionCommand;
use crate::scene::model::wire_model::WireModel;
use crate::command::result::DocumentEdit;

/// What a radial pick was, so its options can switch the kind.
#[derive(Clone)]
struct RadialPick {
    entity: EntityType,
    handle: Handle,
    point: DVec3,
    circle: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Linear,
    Aligned,
    Radius,
    Diameter,
    ArcLength,
    Angular,
    Ordinate,
    /// A baseline series run from DIM's options.
    Series,
    /// A continued series run from DIM's options.
    Continued,
}

pub struct DimCommand {
    plane: WorkingPlane,
    inner: Option<(Kind, Box<dyn CadCommand>)>,
    /// The first point of a dimension started from a point, while its second
    /// one is awaited.
    first_point: Option<DVec3>,
    radial: Option<RadialPick>,
    picked: Option<EntityType>,
    /// The Layer option is waiting for a name.
    layer: bool,
    /// The layer DIM was started with ("." = the current one).
    current_layer: String,
    /// The object picked at the Layer prompt, whose layer is taken.
    layer_pick: Option<EntityType>,
    /// The dimension just placed and the ones it lies over, while DIM asks
    /// what to do with them; `true` in a continued series, which offers only
    /// Break up and None.
    overlap: Option<(Handle, Vec<Handle>, bool)>,
    /// Set while this is POWERDIM.
    power: Option<Box<Power>>,
}

thread_local! {
    /// The next default at DIM's own overlap question ('M', 'R' or 'N'; Break
    /// up is not kept, Move away comes back after it). Kept for the session.
    static OVERLAP_DEFAULT: std::cell::Cell<u8> = const { std::cell::Cell::new(b'M') };
}
thread_local! {
    /// The continued series' answer chosen last ('B' or 'N').
    static CONTINUE_OVERLAP_DEFAULT: std::cell::Cell<u8> = const { std::cell::Cell::new(b'B') };
}

fn overlap_default(continued: bool) -> u8 {
    if continued {
        CONTINUE_OVERLAP_DEFAULT.get()
    } else {
        OVERLAP_DEFAULT.get()
    }
}

impl DimCommand {
    pub fn new(current_layer: String) -> Self {
        Self {
            plane: WorkingPlane::default(),
            inner: None,
            first_point: None,
            radial: None,
            picked: None,
            layer: false,
            current_layer,
            layer_pick: None,
            overlap: None,
            power: None,
        }
    }

    /// DIM as POWERDIM.
    pub fn with_power(mut self, power: Power) -> Self {
        self.power = Some(Box::new(power));
        self
    }

    /// The command's name, which its prompts start with.
    fn title(&self) -> &'static str {
        if self.power.is_some() { "POWERDIM" } else { "DIM" }
    }

    /// `step` handed to the app, which comes back to this command.
    fn hand_off(&self, step: &str) -> CmdResult {
        CmdResult::Dispatch(format!("_{}_{step}", self.title()))
    }

    /// How far POWERDIM moves the dimension line placed at `point`, so it
    /// stands an even distance off the object or its neighbours.
    fn locked(&self, point: DVec3) -> Option<DVec3> {
        let power = self.power.as_ref()?;
        let (kind, command) = self.inner.as_ref()?;
        let input = command.dimension_input()?;
        if !matches!(kind, Kind::Linear | Kind::Aligned) || !input.dimension_placement_pending() {
            return None;
        }
        let line_at = |point: DVec3| {
            let entity = input.dimension_preview(point)?.pop()?.entity;
            DimensionLine::of(crate::entities::dimension::as_dimension(&entity)?)
        };
        let line = line_at(point)?;
        let offset = line.lock(&power.lines, power.step)?;
        let place = line.moved(point, offset);
        // Not over to where the place asks for a dimension of another way.
        line_at(place)?.runs_along(&line).then_some(place)
    }

    /// The dimension a pick of the hovered object would start, shown one
    /// step off a line and at the cursor for a circle or an arc.
    fn hovered_dimension(&self) -> Option<Vec<DimensionPreview>> {
        let power = self.power.as_ref()?;
        if self.layer || power.chamfer.is_some() || power.affix.is_some() {
            return None;
        }
        let (handle, entity, point) = power.hover.clone()?;
        let place = match source_of(&entity) {
            Source::Line => {
                let (first, second) = dimension_source_points(&entity, point)?;
                let along = self.plane.to_local(second) - self.plane.to_local(first);
                let across = DVec3::new(-along.y, along.x, 0.0).try_normalize()?;
                self.plane.to_world(self.plane.to_local(point) + across * power.step)
            }
            Source::Circle | Source::Arc => point,
            Source::Other => return None,
        };
        let mut probe = Self::new(String::new());
        probe.set_working_plane(self.plane);
        probe.picked = Some(entity);
        let _ = probe.on_entity_pick(handle, point);
        probe.inner()?.dimension_input()?.dimension_preview(place)
    }

    /// POWERDIM's Chamfer: the picked line of the chamfer, then the side it
    /// is measured along. The dimension reads `2 x 45°`.
    fn pick_chamfer(&mut self, entity: &EntityType, handle: Handle, point: DVec3) -> CmdResult {
        let ends = matches!(source_of(entity), Source::Line)
            .then(|| dimension_source_points(entity, point))
            .flatten();
        let (Some((first, second)), Some(power)) = (ends, self.power.as_mut()) else {
            return CmdResult::ReportMessage(crate::tr!("power-dim", "no-line"));
        };
        let Some(Some((chamfer, from, to))) = power.chamfer else {
            power.chamfer = Some(Some((handle, first, second)));
            return CmdResult::NeedPoint;
        };
        let along = |a: DVec3, b: DVec3| (self.plane.to_local(b) - self.plane.to_local(a)).truncate();
        let (slope, side) = (along(from, to), along(first, second));
        let angle = slope.perp_dot(side).abs().atan2(slope.dot(side).abs()).to_degrees();
        if angle.is_nan() || angle < 1.0e-6 {
            return CmdResult::ReportMessage(crate::tr!("power-dim", "parallel-side"));
        }
        power.chamfer = None;
        let degrees = format!("{angle:.2}");
        let degrees = degrees.trim_end_matches('0').trim_end_matches('.');
        let mut command: Box<dyn CadCommand> = Box::new(LinearDimensionCommand::along(
            chamfer,
            from,
            to,
            side.y.atan2(side.x),
            format!("<> x {degrees}%%d"),
        ));
        command.set_working_plane(self.plane);
        self.inner = Some((Kind::Linear, command));
        CmdResult::NeedPoint
    }

    fn answer_overlap(&mut self, choice: u8) -> CmdResult {
        let Some((new, others, continued)) = self.overlap.take() else {
            return CmdResult::NeedPoint;
        };
        if continued {
            CONTINUE_OVERLAP_DEFAULT.set(choice);
        } else {
            let next = if choice == b'B' { b'M' } else { choice };
            OVERLAP_DEFAULT.set(next);
        }
        CmdResult::Dispatch(format!(
            "_DIM_OVERLAP {} {} {}",
            choice as char,
            new.value(),
            others
                .iter()
                .map(|handle| handle.value().to_string())
                .collect::<Vec<_>>()
                .join(",")
        ))
    }

    /// DIM at its Layer prompt, which repeats until Enter or eXit.
    pub fn at_layer(current_layer: String) -> Self {
        Self {
            layer: true,
            ..Self::new(current_layer)
        }
    }

    /// DIM running a command it handed off (the Baseline and Continue
    /// series); Enter at that command's first prompt comes back to DIM.
    pub fn adopt(&mut self, command: Box<dyn CadCommand>, continued: bool) {
        let kind = if continued {
            Kind::Continued
        } else {
            Kind::Series
        };
        self.inner = Some((kind, command));
    }

    fn start(&mut self, kind: Kind) -> &mut Box<dyn CadCommand> {
        let mut command: Box<dyn CadCommand> = match kind {
            Kind::Linear if self.power.is_some() => Box::new(LinearDimensionCommand::following()),
            Kind::Linear => Box::new(LinearDimensionCommand::new()),
            Kind::Aligned => Box::new(AlignedDimensionCommand::new()),
            Kind::Radius => Box::new(RadialDimensionCommand::radius()),
            Kind::Diameter => Box::new(RadialDimensionCommand::diameter()),
            Kind::ArcLength => Box::new(ArcLengthDimensionCommand::new()),
            Kind::Angular => Box::new(AngularDimensionCommand::new()),
            Kind::Ordinate => Box::new(OrdinateDimCommand::new()),
            Kind::Series | Kind::Continued => unreachable!("a series is adopted, not started"),
        };
        command.set_working_plane(self.plane);
        &mut self.inner.insert((kind, command)).1
    }

    /// A pick replayed into a dimension command whose first prompt picks an
    /// object.
    fn start_picked(
        &mut self,
        kind: Kind,
        entity: EntityType,
        handle: Handle,
        point: DVec3,
    ) -> CmdResult {
        let command = self.start(kind);
        if !command.needs_entity_pick() {
            // DIMLINEAR / DIMALIGNED pick objects after an Enter.
            let _ = command.on_enter();
        }
        if let Some(c) = command.pick_injection_mut() {
            c.inject_picked_entity(entity);
        }
        let result = command.on_entity_pick(handle, point);
        self.wrap(result)
    }

    /// The inner command's result: a finished dimension keeps DIM running.
    fn wrap(&mut self, result: CmdResult) -> CmdResult {
        match result {
            CmdResult::Edit(DocumentEdit::CommitDimension {
                entity,
                association,
                preserve_base_style,
                continue_command,
            }) => {
                if !continue_command {
                    self.reset();
                }
                CmdResult::Edit(DocumentEdit::CommitDimension {
                    entity,
                    association,
                    preserve_base_style,
                    continue_command: true,
                })
            }
            other => other,
        }
    }

    fn reset(&mut self) {
        self.inner = None;
        self.first_point = None;
        self.radial = None;
        self.picked = None;
        if let Some(power) = self.power.as_mut() {
            power.select_only = false;
            power.edited = None;
            power.hover = None;
        }
    }

    fn inner(&self) -> Option<&dyn CadCommand> {
        self.inner.as_ref().map(|(_, command)| command.as_ref())
    }

    /// The kind a radial option switches to, with the same pick.
    fn switch_radial(&mut self, kind: Kind) -> Option<CmdResult> {
        let pick = self.radial.clone()?;
        if kind == Kind::ArcLength && pick.circle {
            return None;
        }
        Some(self.start_picked(kind, pick.entity, pick.handle, pick.point))
    }
}

/// A line-like source has two ends; circles and arcs are radial.
enum Source {
    Line,
    Circle,
    Arc,
    Other,
}

fn source_of(entity: &EntityType) -> Source {
    match entity {
        EntityType::Line(_)
        | EntityType::LwPolyline(_)
        | EntityType::Polyline(_)
        | EntityType::Polyline2D(_) => Source::Line,
        EntityType::Circle(_) => Source::Circle,
        EntityType::Arc(_) => Source::Arc,
        _ => Source::Other,
    }
}

impl DimCommand {
    fn dim_prompt(&self) -> String {
        if let Some((_, _, continued)) = &self.overlap {
            let default = match overlap_default(*continued) {
                b'B' => "Break up",
                b'R' => "Replace",
                b'N' => "None",
                _ => "Move away",
            };
            return if *continued {
                crate::tr!("dim-cmd", "overlap-continue", default = default)
            } else {
                crate::tr!("dim-cmd", "overlap", default = default)
            };
        }
        if self.layer {
            return crate::tr!("dim-cmd", "layer", current = self.current_layer.clone());
        }
        if let Some(pick) = &self.radial {
            if self
                .inner()
                .is_some_and(|command| command.dimension_input().is_some_and(|c| c.dimension_placement_pending()))
            {
                return if pick.circle {
                    crate::tr!("dim-cmd", "diameter-location")
                } else {
                    crate::tr!("dim-cmd", "radius-location")
                };
            }
        }
        match self.inner() {
            // The inner command's prompt, under DIM's name.
            Some(command) => {
                let prompt = command.prompt();
                match prompt.split_once("  ") {
                    Some((_, rest)) => format!("DIM  {rest}"),
                    None => prompt,
                }
            }
            None => match &self.power {
                Some(power) => power.prompt(),
                None => crate::tr!("dim-cmd", "main"),
            },
        }
    }
}

impl CadCommand for DimCommand {
    fn name(&self) -> &'static str {
        self.title()
    }

    fn set_working_plane(&mut self, plane: WorkingPlane) {
        self.plane = plane;
        if let Some((_, command)) = self.inner.as_mut() {
            command.set_working_plane(plane);
        }
    }

    fn prompt(&self) -> String {
        let prompt = self.dim_prompt();
        // DIM's own prompts, under the name the command runs by.
        match prompt.strip_prefix("DIM ") {
            Some(rest) => format!("{} {rest}", self.title()),
            None => prompt,
        }
    }

    fn options(&self) -> Vec<CmdOption> {
        if let Some((_, _, continued)) = &self.overlap {
            if *continued {
                return vec![CmdOption::new("Break up", "B"), CmdOption::new("None", "N")];
            }
            return vec![
                CmdOption::new("Move away", "M"),
                CmdOption::new("Break up", "B"),
                CmdOption::new("Replace", "R"),
                CmdOption::new("None", "N"),
            ];
        }
        if self.layer {
            return vec![CmdOption::new("?", "?"), CmdOption::new("eXit", "X")];
        }
        if let Some(pick) = &self.radial {
            if self
                .inner()
                .is_some_and(|command| command.dimension_input().is_some_and(|c| c.dimension_placement_pending()))
            {
                let mut options = Vec::new();
                if pick.circle {
                    options.push(CmdOption::new("Radius", "RADIUS"));
                } else {
                    options.push(CmdOption::new("Diameter", "DIAMETER"));
                }
                options.push(CmdOption::new("Jogged", "JOGGED"));
                options.push(CmdOption::new("Angular", "ANGULAR"));
                if !pick.circle {
                    options.push(CmdOption::new("Arc length", "ARCLENGTH"));
                }
                if let Some(command) = self.inner() {
                    options.extend(command.options());
                }
                return options;
            }
        }
        match self.inner() {
            Some(command) => command.options(),
            None if self.power.is_some() => self.power.as_ref().map_or(Vec::new(), |power| power.options()),
            None => vec![
                CmdOption::new("Angular", "ANGULAR"),
                CmdOption::new("Baseline", "BASELINE"),
                CmdOption::new("Continue", "CONTINUE"),
                CmdOption::new("Ordinate", "ORDINATE"),
                CmdOption::new("aliGn", "ALIGN"),
                CmdOption::new("Distribute", "DISTRIBUTE"),
                CmdOption::new("Layer", "LAYER"),
                CmdOption::new("Undo", "UNDO"),
            ],
        }
    }

    fn input_kind(&self) -> InputKind {
        match self.inner() {
            Some(command) => command.input_kind(),
            // A prefix may hold spaces.
            None if self.power.as_ref().is_some_and(|power| power.affix.is_some()) => InputKind::FreeText,
            None => InputKind::Point,
        }
    }

    #[allow(deprecated)]
    fn wants_text_input(&self) -> bool {
        self.layer
            || self.power.as_ref().is_some_and(|power| power.affix.is_some())
            || self
                .inner()
                .is_some_and(|command| command.wants_text_input())
    }

    fn point_step_accepts_keywords(&self) -> bool {
        self.inner()
            .is_none_or(|command| command.point_step_accepts_keywords())
    }

    fn needs_entity_pick(&self) -> bool {
        if self.overlap.is_some() {
            return false;
        }
        match self.inner() {
            Some(command) => command.needs_entity_pick(),
            // The main prompt picks objects and takes points; the Layer
            // prompt takes a picked object's layer.
            None => !self.power.as_ref().is_some_and(|power| power.affix.is_some()),
        }
    }

    fn on_entity_pick(&mut self, handle: Handle, pt: DVec3) -> CmdResult {
        if let Some((_, command)) = self.inner.as_mut() {
            let result = command.on_entity_pick(handle, pt);
            return self.wrap(result);
        }
        if self.layer {
            return match self.layer_pick.take() {
                Some(entity) if !handle.is_null() => {
                    let layer = entity.common().layer.clone();
                    self.current_layer = layer.clone();
                    self.hand_off(&format!("LAYER {layer}"))
                }
                _ => CmdResult::NeedPoint,
            };
        }
        let Some(entity) = self.picked.take() else {
            return CmdResult::NeedPoint;
        };
        if let Some(power) = self.power.as_mut() {
            if power.chamfer.is_some() {
                return self.pick_chamfer(&entity, handle, pt);
            }
            // A dimension is toleranced; anything else starts the next one.
            power.edited = None;
            if let Some(dimension) = crate::entities::dimension::as_dimension(&entity) {
                power.edit(handle, dimension);
                return CmdResult::NeedPoint;
            }
        }
        match source_of(&entity) {
            Source::Line => {
                // A slanted line, or the slanted polyline segment under the
                // pick, is measured along itself. In POWERDIM the place of
                // the dimension line says how.
                let slanted = dimension_source_points(&entity, pt).is_some_and(|(first, second)| {
                    let d = self.plane.to_local(second) - self.plane.to_local(first);
                    d.x.abs() > 1e-9 && d.y.abs() > 1e-9
                });
                let kind = if slanted && self.power.is_none() { Kind::Aligned } else { Kind::Linear };
                self.start_picked(kind, entity, handle, pt)
            }
            Source::Circle | Source::Arc => {
                let circle = matches!(entity, EntityType::Circle(_));
                self.radial = Some(RadialPick {
                    entity: entity.clone(),
                    handle,
                    point: pt,
                    circle,
                });
                let kind = if circle { Kind::Diameter } else { Kind::Radius };
                self.start_picked(kind, entity, handle, pt)
            }
            Source::Other => CmdResult::NeedPoint,
        }
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        if self.overlap.is_some() || (self.layer && self.inner.is_none()) {
            return CmdResult::NeedPoint;
        }
        // A click where the preview locked places the line there; a typed
        // point stays as typed.
        let clicked = self
            .power
            .as_ref()
            .and_then(|power| power.cursor.get())
            .is_some_and(|cursor| cursor.distance(pt) <= 1.0e-9 * (1.0 + pt.length()));
        let pt = if clicked { self.locked(pt).unwrap_or(pt) } else { pt };
        if let Some(power) = self.power.as_mut() {
            if self.inner.is_none() && (power.select_only || power.chamfer.is_some() || power.affix.is_some()) {
                return CmdResult::NeedPoint;
            }
            power.edited = None;
        }
        if let Some((kind, command)) = self.inner.as_mut() {
            // A slanted pair of points is dimensioned along itself.
            if self.power.is_none() && *kind == Kind::Linear && command.dimension_input().map_or(Vec::new(), |c| c.dimension_acquired_points()).len() == 1 {
                if let Some(first) = self.first_point {
                    let d = self.plane.to_local(pt) - self.plane.to_local(first);
                    if d.x.abs() > 1e-9 && d.y.abs() > 1e-9 {
                        let aligned = self.start(Kind::Aligned);
                        let _ = aligned.on_point(first);
                        let result = aligned.on_point(pt);
                        return self.wrap(result);
                    }
                }
            }
            let result = command.on_point(pt);
            return self.wrap(result);
        }
        self.first_point = Some(pt);
        let command = self.start(Kind::Linear);
        let result = command.on_point(pt);
        self.wrap(result)
    }

    fn on_enter(&mut self) -> CmdResult {
        if let Some((_, _, continued)) = &self.overlap {
            let choice = overlap_default(*continued);
            return self.answer_overlap(choice);
        }
        if self.layer {
            self.layer = false;
            return CmdResult::NeedPoint;
        }
        match self.inner.as_mut() {
            Some((_, command)) => {
                let result = command.on_enter();
                match result {
                    // Enter that ends the inner command returns to DIM.
                    CmdResult::Cancel => {
                        self.reset();
                        CmdResult::NeedPoint
                    }
                    other => self.wrap(other),
                }
            }
            // Enter at DIM's own prompt ends it quietly. POWERDIM first
            // leaves the option or the dimension in hand, then asks for an
            // object, then ends.
            None => {
                if let Some(power) = self.power.as_mut() {
                    if power.affix.take().is_some()
                        || power.chamfer.take().is_some()
                        || power.edited.take().is_some()
                        || !std::mem::replace(&mut power.select_only, true)
                    {
                        return CmdResult::NeedPoint;
                    }
                }
                CmdResult::Measurement(String::new())
            }
        }
    }

    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        if let Some((_, _, continued)) = &self.overlap {
            let word = text.trim().trim_start_matches('_').to_ascii_uppercase();
            let choice = match word.as_str() {
                "M" | "MOVE" | "MOVE AWAY" if !*continued => b'M',
                "B" | "BREAK" | "BREAK UP" => b'B',
                "R" | "REPLACE" if !*continued => b'R',
                "N" | "NONE" => b'N',
                _ => return None,
            };
            return Some(self.answer_overlap(choice));
        }
        if self.layer {
            let value = text.trim().trim_matches('"');
            return Some(match value.to_ascii_uppercase().as_str() {
                "" => CmdResult::NeedPoint,
                "X" | "EXIT" | "_X" | "_EXIT" => {
                    self.layer = false;
                    CmdResult::NeedPoint
                }
                "?" => self.hand_off("LAYER_LIST"),
                _ => {
                    self.current_layer = value.to_string();
                    self.hand_off(&format!("LAYER {value}"))
                }
            });
        }
        let keyword = text
            .trim()
            .trim_start_matches(['_', '.'])
            .to_ascii_uppercase();
        if self.radial.is_some()
            && self
                .inner()
                .is_some_and(|command| command.dimension_input().is_some_and(|c| c.dimension_placement_pending()))
        {
            let switched = match keyword.as_str() {
                "R" | "RADIUS" => self.switch_radial(Kind::Radius),
                "D" | "DIAMETER" => self.switch_radial(Kind::Diameter),
                "L" | "ARCLENGTH" => self.switch_radial(Kind::ArcLength),
                "A" | "ANGULAR" => {
                    let pick = self.radial.clone()?;
                    Some(self.start_picked(Kind::Angular, pick.entity, pick.handle, pick.point))
                }
                // Jogged needs the drawing's dimension defaults.
                "J" | "JOGGED" => Some(CmdResult::Dispatch("DIMJOGGED".into())),
                _ => None,
            };
            if switched.is_some() {
                return switched;
            }
        }
        if let Some((_, command)) = self.inner.as_mut() {
            // DIM names the text angle "text aNgle".
            let text = if command.dimension_input().is_some_and(|c| c.dimension_placement_pending())
                && matches!(keyword.as_str(), "N" | "ANGLE")
            {
                "A"
            } else {
                text
            };
            let result = command.on_text_input(text)?;
            return Some(self.wrap(result));
        }
        if let Some(power) = self.power.as_mut() {
            if power.affix.is_some() {
                return power.take_affix(text);
            }
            if let Some(result) = power.take_tolerance(text) {
                return Some(result);
            }
            match keyword.as_str() {
                "H" | "CHAMFER" => {
                    power.edited = None;
                    power.chamfer = Some(None);
                    return Some(CmdResult::NeedPoint);
                }
                "CHAIN" => return Some(self.hand_off("CONTINUE")),
                "P" | "UPDATE" => return Some(self.hand_off("UPDATE")),
                _ => {}
            }
        }
        match keyword.as_str() {
            "A" | "AN" | "ANG" | "ANGULAR" => {
                self.start(Kind::Angular);
                Some(CmdResult::NeedPoint)
            }
            "O" | "ORD" | "ORDINATE" => {
                self.start(Kind::Ordinate);
                Some(CmdResult::NeedPoint)
            }
            // The continued and baseline series need the last dimension.
            // Both series pick their first dimension and come back to DIM.
            "B" | "BASELINE" => Some(self.hand_off("BASELINE")),
            "C" | "CONTINUE" => Some(self.hand_off("CONTINUE")),
            "G" | "ALIGN" => Some(self.hand_off("ALIGN")),
            "D" | "DISTRIBUTE" => Some(self.hand_off("DISTRIBUTE")),
            "L" | "LAYER" => {
                self.layer = true;
                Some(CmdResult::NeedPoint)
            }
            "U" | "UNDO" => Some(self.hand_off("UNDO")),
            _ => None,
        }
    }

    fn on_mouse_move(&mut self, pt: DVec3) -> Option<WireModel> {
        let pt = self.locked(pt).unwrap_or(pt);
        self.inner
            .as_mut()
            .and_then(|(_, command)| command.on_mouse_move(pt))
    }

    fn on_editor_closed(&mut self, committed: bool) -> CmdResult {
        match self.inner.as_mut() {
            Some((_, command)) => {
                let result = command.on_editor_closed(committed);
                self.wrap(result)
            }
            None => CmdResult::NeedPoint,
        }
    }

    fn on_undo_step(&mut self) -> Option<CmdResult> {
        let (_, command) = self.inner.as_mut()?;
        let result = command.on_undo_step()?;
        Some(self.wrap(result))
    }

    fn dynamic_input(&self) -> Option<&dyn crate::command::DynamicInput> {
        Some(self)
    }

    fn dimension_input(&self) -> Option<&dyn crate::command::DimensionInput> {
        Some(self)
    }

    fn dimension_input_mut(&mut self) -> Option<&mut dyn crate::command::DimensionInput> {
        Some(self)
    }

    fn text_editing(&self) -> Option<&dyn crate::command::TextEditing> {
        Some(self)
    }

    fn text_editing_mut(&mut self) -> Option<&mut dyn crate::command::TextEditing> {
        Some(self)
    }

    fn hover_entity(&self) -> Option<&dyn crate::command::HoverEntity> {
        (self.power.is_some() && self.inner.is_none()).then_some(self as _)
    }

    fn hover_entity_mut(&mut self) -> Option<&mut dyn crate::command::HoverEntity> {
        if self.power.is_some() && self.inner.is_none() { Some(self) } else { None }
    }

    fn entity_pick_options(&self) -> Option<&dyn crate::command::EntityPickOptions> {
        Some(self)
    }

    fn entity_pick_options_mut(&mut self) -> Option<&mut dyn crate::command::EntityPickOptions> {
        Some(self)
    }

    fn pick_injection(&self) -> Option<&dyn crate::command::PickInjection> {
        Some(self)
    }

    fn pick_injection_mut(&mut self) -> Option<&mut dyn crate::command::PickInjection> {
        Some(self)
    }
}

impl crate::command::PickInjection for DimCommand {
    fn inject_before_entity_pick(&self) -> bool {
        self.inner()
            .is_none_or(|command| command.pick_injection().is_some_and(|c| c.inject_before_entity_pick()))
    }
    fn inject_picked_entity(&mut self, entity: EntityType) {
        match self.inner.as_mut() {
            Some((_, command)) => command.pick_injection_mut().map_or((), |c| c.inject_picked_entity(entity)),
            None if self.layer => self.layer_pick = Some(entity),
            None => self.picked = Some(entity),
        }
    }
}

impl crate::command::HoverEntity for DimCommand {
    fn on_hover_entity(&mut self, handle: Handle, pt: DVec3) -> Vec<WireModel> {
        if let Some(power) = self.power.as_mut() {
            power.hover = power
                .hover
                .take()
                .filter(|(hovered, ..)| *hovered == handle)
                .map(|(hovered, entity, _)| (hovered, entity, pt));
        }
        Vec::new()
    }
    fn wants_hover_entity(&self, handle: Handle) -> bool {
        self.power.as_ref().is_some_and(|power| {
            !handle.is_null() && power.hover.as_ref().is_none_or(|(hovered, ..)| *hovered != handle)
        })
    }
    fn inject_hover_entity(&mut self, handle: Handle, entity: EntityType) {
        if let Some(power) = self.power.as_mut() {
            power.hover = Some((handle, entity, DVec3::ZERO));
        }
    }
    fn hover_shows_dimension(&self) -> bool {
        self.power.as_ref().is_some_and(|power| power.hover.is_some())
    }
}

impl crate::command::EntityPickOptions for DimCommand {
    fn entity_pick_accepts_points(&self) -> bool {
        match self.inner() {
            Some(command) => command.entity_pick_options().is_some_and(|c| c.entity_pick_accepts_points()),
            None if self.power.as_ref().is_some_and(|p| p.select_only || p.chamfer.is_some()) => false,
            None => true,
        }
    }
    fn entity_pick_highlights_hover(&self) -> bool {
        self.inner()
            .is_none_or(|command| command.entity_pick_options().is_some_and(|c| c.entity_pick_highlights_hover()))
    }
    /// A polyline's segment is what a pick dimensions: the hover rings it.
    fn entity_pick_part(&self) -> Option<crate::scene::sub_select::PartPick> {
        Some(crate::scene::sub_select::PartPick::Segment)
    }
}

impl crate::command::TextEditing for DimCommand {
    fn on_editor_text(&mut self, value: String) {
        if let Some((_, command)) = self.inner.as_mut() {
            if let Some(c) = command.text_editing_mut() {
                c.on_editor_text(value);
            }
        }
    }
    fn text_field(&self) -> Option<(String, Vec<Handle>)> {
        self.inner()?.text_editing().and_then(|c| c.text_field())
    }
}

impl crate::command::DimensionInput for DimCommand {
    fn ask_dim_overlap(&mut self, new: Handle, others: Vec<Handle>) -> bool {
        let continued = match &self.inner {
            None if !self.layer && self.overlap.is_none() => false,
            Some((Kind::Continued, _)) => true,
            _ => return false,
        };
        self.overlap = Some((new, others, continued));
        true
    }
    fn dimension_preview(&self, cursor: DVec3) -> Option<Vec<DimensionPreview>> {
        let Some(command) = self.inner() else {
            return self.hovered_dimension();
        };
        if let Some(power) = &self.power {
            power.cursor.set(Some(cursor));
        }
        let cursor = self.locked(cursor).unwrap_or(cursor);
        command.dimension_input().and_then(|c| c.dimension_preview(cursor))
    }
    fn is_power_dimension(&self) -> bool {
        self.power.is_some()
    }
    fn dimension_placed(&mut self, new: Handle, entity: &EntityType, lines: Vec<DimensionLine>) {
        let at_main_prompt = self.inner.is_none();
        if let Some(power) = self.power.as_mut() {
            power.lines = lines;
            power.cursor.set(None);
            // A baseline series or a chain goes on; a single dimension takes
            // its tolerance.
            if let (true, Some(dimension)) = (at_main_prompt, crate::entities::dimension::as_dimension(entity)) {
                power.edit(new, dimension);
            }
        }
    }
    fn measures_through_viewports(&self) -> bool {
        true
    }
    fn dimension_placement_pending(&self) -> bool {
        self.inner()
            .is_some_and(|command| command.dimension_input().is_some_and(|c| c.dimension_placement_pending()))
    }
    fn dimension_acquired_points(&self) -> Vec<DVec3> {
        self.inner()
            .map(|command| command.dimension_input().map_or(Vec::new(), |c| c.dimension_acquired_points()))
            .unwrap_or_default()
    }
}

impl crate::command::DynamicInput for DimCommand {
    fn dyn_spec(&self) -> Option<DynSpec> {
        self.inner()?.dynamic_input().and_then(|c| c.dyn_spec())
    }
}

inventory::submit!(crate::command::CommandRegistration { names: &["DIM"] });
