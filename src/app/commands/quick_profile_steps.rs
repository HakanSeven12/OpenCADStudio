//! QUICKPROFILE across an alignment in the application: the first cross
//! section at the step nearest where the alignment was picked, and each
//! step after it (the buttons, a typed chainage, the arrow keys while the
//! pallet has the keys, a new width). The clouds and IFC objects are cut
//! again for each step: a cut under way stops, and a file already read is
//! not read again.

use crate::app::{ArrowKey, Message, OpenCADStudio};
use crate::modules::civil::point_alignment::StationReader;
use crate::modules::civil::quick_profile::Section;
use crate::modules::civil::quick_profile_steps::{across, nearest, road, step, steps};
use crate::ui::dock::PanelId;
use crate::ui::window::quick_profile::{read_station, QuickProfileMsg};
use document::Handle;
use iced::Task;

/// The interval when none reads: the one Settings start with.
const INTERVAL: f64 = 10.0;

impl OpenCADStudio {
    /// The first cross section across alignment `alignment` of tab `i`, at
    /// the step nearest `at` (where it was picked).
    pub(in crate::app) fn quick_profile_across(&self, i: usize, alignment: Handle, at: [f64; 2]) -> Result<Section, String> {
        let doc = &self.tabs[i].scene.session.document;
        let (line, _) = road(doc, alignment).ok_or_else(|| crate::tr!("quick-profile", "not-alignment"))?;
        let picked = doc.get_entity(alignment).and_then(StationReader::of).and_then(|r| r.at(at[0], at[1]));
        let palette = &self.palettes.quick_profile;
        let all = steps(&line, palette.steps.interval().unwrap_or(INTERVAL));
        let chainage = picked.and_then(|c| nearest(&all, c)).unwrap_or(all[0]);
        // Widths that do not read are refused with the cross section's words.
        let (left, right) = palette.steps.widths().unwrap_or((0.0, 0.0));
        across(doc, alignment, chainage, left, right)
    }

    /// A step of the cross section in front in tab `i`: `Step`, `StationGo`
    /// or a new width. The section in front is put in its place, or what is
    /// wrong is said on the command line and it stays.
    pub(in crate::app) fn quick_profile_step(&mut self, i: usize, m: &QuickProfileMsg) -> Task<Message> {
        let tab = self.tabs[i].id;
        let palette = &self.palettes.quick_profile;
        let Some(profile) = palette.profile(tab) else { return Task::none() };
        let Some(at) = profile.section.across.clone() else { return Task::none() };
        let doc = &self.tabs[i].scene.session.document;
        // The alignment may have been changed or erased since.
        let Some((line, _)) = road(doc, at.alignment) else {
            self.command_line.push_error(&crate::tr!("quick-profile", "not-alignment"));
            return Task::none();
        };
        let chainage = match m {
            QuickProfileMsg::Step(forward) => match step(&steps(&line, palette.steps.interval().unwrap_or(INTERVAL)), at.chainage, *forward) {
                Some(c) => c,
                // At the end: nothing further.
                None => return Task::none(),
            },
            QuickProfileMsg::StationGo => {
                let typed = profile.typed.clone().unwrap_or_default();
                match read_station(&typed).and_then(|s| line.chainage_of(s)) {
                    Some(c) => c,
                    None => {
                        self.command_line.push_error(&crate::tr!("quick-profile", "station-not-on", station = typed.trim().to_string()));
                        return Task::none();
                    }
                }
            }
            _ => at.chainage,
        };
        // A width being typed that does not read yet keeps the section.
        let Some((left, right)) = palette.steps.widths() else { return Task::none() };
        match across(doc, at.alignment, chainage, left, right) {
            Ok(section) => self.palettes.quick_profile.step_to(tab, section),
            Err(e) => {
                self.command_line.push_error(&e);
                return Task::none();
            }
        }
        self.quick_profile_preview(i);
        Task::batch([self.quick_profile_cut(i), self.quick_profile_bodies(i)])
    }

    /// An arrow key for the pallet: across an alignment, while the pallet
    /// was pressed last and no command runs, Right and Up step ahead, Left
    /// and Down back. A text box being typed in keeps its arrows (they never
    /// come here).
    pub(in crate::app) fn quick_profile_arrow(&mut self, direction: ArrowKey) -> Option<Task<Message>> {
        let i = self.active_tab;
        if self.windows.keyboard_panel != Some(PanelId::QuickProfile) || !self.dock_panel_visible(PanelId::QuickProfile) || self.tabs[i].active_cmd.is_some() {
            return None;
        }
        self.palettes.quick_profile.profile(self.tabs[i].id)?.section.across.as_ref()?;
        let forward = matches!(direction, ArrowKey::Right | ArrowKey::Up);
        Some(self.quick_profile_step(i, &QuickProfileMsg::Step(forward)))
    }
}
