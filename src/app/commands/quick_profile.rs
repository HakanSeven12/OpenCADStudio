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

    /// The tab the section was taken in, if it is still open.
    fn quick_profile_tab(&self) -> Option<usize> {
        let tab = self.palettes.quick_profile.tab;
        self.palettes.quick_profile.section.as_ref()?;
        self.tabs.iter().position(|t| t.id == tab)
    }

    /// Draws the section line and the cursor's marker over tab `i`.
    fn quick_profile_preview(&mut self, i: usize) {
        // A command owns the preview while it runs.
        if self.tabs[i].active_cmd.is_some() {
            return;
        }
        let Some(section) = self.palettes.quick_profile.section.as_ref() else { return };
        let mut wires = vec![WireModel::solid_f64("quick_profile".into(), section.path.iter().map(|p| [p[0], p[1], 0.0]).collect(), COLOR, false)];
        if let Some(at) = self.palettes.quick_profile.cursor.and_then(|c| plan_at(&section.path, c)) {
            // A cross a fiftieth of the section long, at least a metre.
            let r = (section.length / 50.0).max(1.0);
            for (dx, dy) in [(r, r), (r, -r)] {
                wires.push(WireModel::solid_f64("quick_profile_marker".into(), vec![[at[0] - dx, at[1] - dy, 0.0], [at[0] + dx, at[1] + dy, 0.0]], COLOR, false));
            }
        }
        self.tabs[i].scene.set_preview_wires(wires);
    }

    /// The pallet was closed: the plan preview goes with it.
    pub(in crate::app) fn quick_profile_closed(&mut self) {
        let shown = self.palettes.quick_profile.show;
        self.palettes.quick_profile.show = false;
        self.palettes.quick_profile.cursor = None;
        if let Some(i) = self.quick_profile_tab().filter(|_| shown) {
            if self.tabs[i].active_cmd.is_none() {
                self.tabs[i].scene.clear_preview_wire();
            }
        }
    }

    pub(in crate::app) fn on_quick_profile(&mut self, m: QuickProfileMsg) -> Task<Message> {
        if m == QuickProfileMsg::Again {
            return self.dispatch_command("QUICKPROFILE");
        }
        let cursor = matches!(m, QuickProfileMsg::Cursor(_));
        self.palettes.quick_profile.update(m);
        if cursor {
            if let Some(i) = self.quick_profile_tab() {
                self.quick_profile_preview(i);
            }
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
