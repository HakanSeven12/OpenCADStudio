//! The commands that place and update drawing views.

use super::*;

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
    pub(super) info: ModelInfo,
    pub(super) orientation: Orientation,
    pub(super) scale: f64,
    /// Whether the scale was typed (it no longer follows the orientation).
    scale_set: bool,
    pub(super) hidden: Option<bool>,
    pub(super) first_angle: bool,
    /// The solids the view is made of.
    pub(super) sources: Vec<Handle>,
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
    pub(super) fn shown(&self) -> &[Handle] {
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

    pub(super) fn hidden(&self) -> bool {
        self.hidden.unwrap_or(!self.orientation.is_isometric())
    }

    pub(super) fn spec(&self) -> ViewSpec {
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
            spec: Box::new(self.spec()),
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
    pub(super) info: ModelInfo,
    pub(super) parent: Option<usize>,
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

    pub(super) fn placement(&self, pt: DVec2) -> Option<((i32, i32), DVec2, ViewSpec)> {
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
        let (Some((toward, at, _)), Some(parent)) =
            (self.placement(pt.truncate()), self.parent)
        else {
            return CmdResult::NeedPoint;
        };
        let parent = self.info.views[parent].handle;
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
                let Some(parent) = self.parent else {
                    return CmdResult::NeedPoint;
                };
                let parent = self.info.views[parent].handle;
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
                let Some(parent) = self.parent else {
                    return Vec::new();
                };
                let parent = &self.info.views[parent];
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

    pub(super) fn scale(&self) -> f64 {
        self.scale.unwrap_or_else(|| {
            let parent = self.parent.map_or(1.0, |k| self.info.views[k].spec.scale);
            default_detail_scale(parent)
        })
    }

    /// `scale` as it is written on the sheet.
    pub(super) fn written(&self, scale: f64) -> f64 {
        scale / self.parent.map_or(1.0, |k| self.info.views[k].spec.scale_of(1.0))
    }

    fn parent_scale(&self) -> f64 {
        self.parent.map_or(1.0, |k| self.info.views[k].spec.scale)
    }
}

/// Whether a detail can be taken of `spec`: of any view but a section (its hatch is not cut
/// to the circle yet) and of no marking.
pub(super) fn detail_parent(spec: &ViewSpec) -> Result<(), String> {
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
            return crate::app::viewport_details::detail_of(handle);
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
                let Some(parent) = self.parent else {
                    return CmdResult::NeedPoint;
                };
                let parent = self.info.views[parent].handle;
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
        return Some(crate::app::viewport_details::start(app, i, None));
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
        .is_none_or(|v| v.trim() != "0");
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
