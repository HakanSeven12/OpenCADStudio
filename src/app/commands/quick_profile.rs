//! QUICKPROFILE in the application: the picked line becomes a section of
//! the drawing, shown in the Quick Profile pallet, with the line and a
//! marker at the chainage under the chart's cursor drawn over the plan as
//! a preview. Nothing is written to the drawing and nothing is undone.

use crate::app::{Message, OpenCADStudio};
use crate::modules::civil::quick_profile::{object_path, parse_picked, plan_at, section, Picked, PICKED};
use crate::scene::WireModel;
use crate::ui::dock::PanelId;
use crate::ui::window::quick_profile::QuickProfileMsg;
use iced::Task;

/// The section line and the marker: yellow, as a temporary graphic.
const COLOR: [f32; 4] = [1.0, 0.85, 0.0, 1.0];

impl OpenCADStudio {
    /// Takes the section along what the command picked in tab `i`.
    pub(in crate::app) fn quick_profile_picked(&mut self, i: usize, rest: &str) {
        let doc = &self.tabs[i].scene.session.document;
        let (path, skip) = match parse_picked(rest) {
            Some(Picked::Points(a, b)) => (Some(vec![a, b]), None),
            Some(Picked::Object(h)) => (doc.get_entity(h).and_then(|e| object_path(doc, e)), Some(h)),
            None => (None, None),
        };
        let Some(path) = path else {
            self.command_line.push_error(&crate::tr!("quick-profile", "no-path"));
            return;
        };
        let section = section(doc, &path, skip);
        if section.surfaces.is_empty() {
            self.command_line.push_info(&crate::tr!("quick-profile", "no-surfaces"));
        }
        let tab = self.tabs[i].id;
        self.palettes.quick_profile.open(tab, section);
        self.float_on_first_open(PanelId::QuickProfile);
        self.dock_open_at_default(PanelId::QuickProfile);
        self.quick_profile_preview(i);
    }

    /// Draws the line of the profile in front in tab `i`, and the cursor's
    /// marker, over the plan; clears them when the tab has no profile.
    fn quick_profile_preview(&mut self, i: usize) {
        // A command owns the preview while it runs.
        if self.tabs[i].active_cmd.is_some() {
            return;
        }
        let Some(profile) = self.palettes.quick_profile.profile(self.tabs[i].id) else {
            self.tabs[i].scene.clear_preview_wire();
            return;
        };
        let section = &profile.section;
        let mut wires = vec![WireModel::solid_f64("quick_profile".into(), section.path.iter().map(|p| [p[0], p[1], 0.0]).collect(), COLOR, false)];
        if let Some(at) = profile.cursor.and_then(|c| plan_at(&section.path, c)) {
            // A cross a fiftieth of the section long, at least a metre.
            let r = (section.length / 50.0).max(1.0);
            for (dx, dy) in [(r, r), (r, -r)] {
                wires.push(WireModel::solid_f64("quick_profile_marker".into(), vec![[at[0] - dx, at[1] - dy, 0.0], [at[0] + dx, at[1] + dy, 0.0]], COLOR, false));
            }
        }
        self.tabs[i].scene.set_preview_wires(wires);
    }

    /// The pallet was closed: the plan previews go with it. The profiles stay
    /// for when it opens again.
    pub(in crate::app) fn quick_profile_closed(&mut self) {
        let shown = self.palettes.quick_profile.show;
        self.palettes.quick_profile.show = false;
        for p in &mut self.palettes.quick_profile.profiles {
            p.cursor = None;
        }
        if !shown {
            return;
        }
        let palette = &self.palettes.quick_profile;
        for t in &mut self.tabs {
            if t.active_cmd.is_none() && palette.profile(t.id).is_some() {
                t.scene.clear_preview_wire();
            }
        }
    }

    pub(in crate::app) fn on_quick_profile(&mut self, m: QuickProfileMsg) -> Task<Message> {
        if m == QuickProfileMsg::Again {
            return self.dispatch_command("QUICKPROFILE");
        }
        let i = self.active_tab;
        let tab = self.tabs[i].id;
        let plan = matches!(m, QuickProfileMsg::Cursor(_) | QuickProfileMsg::Select(_) | QuickProfileMsg::Close(_));
        self.palettes.quick_profile.update(tab, m);
        if plan {
            self.quick_profile_preview(i);
        }
        // The last tab closed closes the pallet.
        if self.palettes.quick_profile.profile(tab).is_none() && self.palettes.quick_profile.show {
            return self.update(Message::Dock(crate::ui::dock::DockMsg::Close(PanelId::QuickProfile)));
        }
        Task::none()
    }
}

fn start_quick_profile_picked(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    app.quick_profile_picked(i, &command_text[PICKED.len()..]);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: PICKED,
    start: start_quick_profile_picked,
});
