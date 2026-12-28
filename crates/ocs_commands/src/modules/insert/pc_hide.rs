// POINTCLOUDHIDE — which point clouds the current view shows.
//
//   Enter an option for the current view [Hide/Only/Show/All] <Hide>:
//   Select the point cloud to hide in the current view, or type its name:
//
// The host applies the choice to the current view alone; the drawing is not
// changed. A hidden cloud cannot be clicked, so Show takes a name.

use document::types::Handle;
use document::EntityType;

use crate::command::{CadCommand, CmdOption, CmdResult, InputKind};

/// The internal command that applies a choice: `<option> <handle>…`.
pub const APPLY: &str = "_POINTCLOUDHIDE_APPLY";

/// What to do with the chosen clouds in one view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HideOption {
    Hide,
    /// Hide every other cloud, and show the chosen ones.
    Only,
    Show,
    /// Show every cloud.
    All,
}

const OPTIONS: [(HideOption, &str, &str); 4] = [
    (HideOption::Hide, "Hide", "H"),
    (HideOption::Only, "Only", "O"),
    (HideOption::Show, "Show", "S"),
    (HideOption::All, "All", "A"),
];

impl HideOption {
    /// The option `word` means: its name, or the start of it.
    pub fn parse(word: &str) -> Option<Self> {
        let word = word.to_ascii_uppercase();
        OPTIONS
            .iter()
            .find(|(_, name, _)| !word.is_empty() && name.to_ascii_uppercase().starts_with(&word))
            .map(|(option, ..)| *option)
    }

    pub fn word(self) -> &'static str {
        OPTIONS.iter().find(|(option, ..)| *option == self).map_or("", |(_, name, _)| name)
    }
}

/// A cloud of the drawing: its handle, its name, and whether the current
/// view hides it.
pub type NamedCloud = (Handle, String, bool);

/// The clouds `text` names: every one of that name, or the one with that
/// handle.
pub fn named(clouds: &[NamedCloud], text: &str) -> Vec<Handle> {
    let text = text.trim().trim_matches('"');
    let same: Vec<Handle> =
        clouds.iter().filter(|(_, name, _)| name.eq_ignore_ascii_case(text)).map(|(handle, ..)| *handle).collect();
    if !same.is_empty() {
        return same;
    }
    let typed = u64::from_str_radix(text, 16).ok();
    clouds.iter().map(|(handle, ..)| *handle).filter(|handle| Some(handle.value()) == typed).collect()
}

pub struct PointCloudHideCommand {
    clouds: Vec<NamedCloud>,
    /// The clouds selected before the command.
    preselected: Vec<Handle>,
    /// `None` while the option is asked for.
    option: Option<HideOption>,
    picked: Option<EntityType>,
}

impl PointCloudHideCommand {
    pub fn new(clouds: Vec<NamedCloud>, preselected: Vec<Handle>, option: Option<HideOption>) -> Self {
        Self { clouds, preselected, option, picked: None }
    }

    fn apply(option: HideOption, handles: &[Handle]) -> CmdResult {
        let mut line = format!("{APPLY} {}", option.word());
        for handle in handles {
            line.push_str(&format!(" {:X}", handle.value()));
        }
        CmdResult::Dispatch(line)
    }

    fn choose(&mut self, option: HideOption) -> CmdResult {
        if option == HideOption::All {
            return Self::apply(option, &[]);
        }
        if option != HideOption::Show && !self.preselected.is_empty() {
            return Self::apply(option, &self.preselected);
        }
        if option == HideOption::Show && !self.clouds.iter().any(|(.., hidden)| *hidden) {
            return CmdResult::ReportError(crate::t!("The current view hides no point cloud.").into_owned());
        }
        self.option = Some(option);
        CmdResult::NeedPoint
    }
}

impl CadCommand for PointCloudHideCommand {
    fn name(&self) -> &'static str {
        "POINTCLOUDHIDE"
    }

    fn prompt(&self) -> String {
        match self.option {
            None | Some(HideOption::All) => {
                crate::t!("Enter an option for the current view [Hide/Only/Show/All] <Hide>:").into_owned()
            }
            Some(HideOption::Hide) => {
                crate::t!("Select the point cloud to hide in the current view, or type its name:").into_owned()
            }
            Some(HideOption::Only) => {
                crate::t!("Select the only point cloud to show in the current view, or type its name:").into_owned()
            }
            Some(HideOption::Show) => {
                let hidden: Vec<&str> =
                    self.clouds.iter().filter(|(.., hidden)| *hidden).map(|(_, name, _)| name.as_str()).collect();
                crate::tf!("Type the name of the point cloud to show again ({}):", hidden.join(", ")).into_owned()
            }
        }
    }

    fn options(&self) -> Vec<CmdOption> {
        if self.option.is_some() {
            return Vec::new();
        }
        OPTIONS.iter().map(|(_, name, key)| CmdOption::new(name, key)).collect()
    }

    /// A name may have spaces in it.
    fn input_kind(&self) -> InputKind {
        if self.option.is_some() { InputKind::FreeText } else { InputKind::SingleToken }
    }

    fn needs_entity_pick(&self) -> bool {
        matches!(self.option, Some(HideOption::Hide | HideOption::Only))
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let text = text.trim();
        let Some(option) = self.option else {
            let chosen = if text.is_empty() { Some(HideOption::Hide) } else { HideOption::parse(text) };
            return Some(match chosen {
                Some(option) => self.choose(option),
                None => CmdResult::ReportError(crate::t!("Invalid option keyword.").into_owned()),
            });
        };
        if text.is_empty() {
            return Some(CmdResult::Cancel);
        }
        let handles = named(&self.clouds, text);
        Some(if handles.is_empty() {
            CmdResult::ReportError(crate::tf!("No point cloud has the name \"{}\".", text).into_owned())
        } else {
            Self::apply(option, &handles)
        })
    }

    fn on_entity_pick(&mut self, handle: Handle, _pt: glam::DVec3) -> CmdResult {
        let picked = self.picked.take();
        match self.option {
            Some(option) if self.clouds.iter().any(|(cloud, ..)| *cloud == handle) => Self::apply(option, &[handle]),
            _ if picked.is_none() => CmdResult::ReportError(crate::t!("Nothing selected.").into_owned()),
            _ => CmdResult::ReportError(crate::t!("The selected object is not a point cloud.").into_owned()),
        }
    }

    fn on_point(&mut self, pt: glam::DVec3) -> CmdResult {
        if self.needs_entity_pick() {
            return self.on_entity_pick(Handle::NULL, pt);
        }
        CmdResult::NeedPoint
    }

    fn on_enter(&mut self) -> CmdResult {
        self.on_text_input("").unwrap_or(CmdResult::Cancel)
    }

    fn pick_injection(&self) -> Option<&dyn crate::command::PickInjection> {
        Some(self)
    }

    fn pick_injection_mut(&mut self) -> Option<&mut dyn crate::command::PickInjection> {
        Some(self)
    }
}

impl crate::command::PickInjection for PointCloudHideCommand {
    fn inject_before_entity_pick(&self) -> bool {
        self.needs_entity_pick()
    }

    fn inject_picked_entity(&mut self, entity: EntityType) {
        self.picked = Some(entity);
    }
}
