use iced::time::{Duration, Instant};
use iced::widget::{column, container, text};
use iced::{Element, Fill, Subscription, Task};

use super::{Message, OpenCADStudio};
use crate::scene::live_map::{GeoMapMode, MapNotice};
use crate::ui::messages::BackgroundMsg;

const LOOK_EVERY: Duration = Duration::from_millis(50);
const TEXT_SIZE: f32 = 10.0;
const MARGIN: f32 = 8.0;

const CHOICES: [(&str, &str, GeoMapMode); 4] = [
    ("Aerial", "AERIAL", GeoMapMode::AERIAL),
    ("Road", "ROAD", GeoMapMode::ROAD),
    ("Hybrid", "HYBRID", GeoMapMode::HYBRID),
    ("oFf", "OFF", GeoMapMode::OFF),
];

pub(super) fn is_a_look(message: &Message) -> bool {
    matches!(message, Message::Background(BackgroundMsg::LiveMapLook))
}

impl OpenCADStudio {
    pub(super) fn follow_live_map(&mut self, only_a_look: bool) {
        let Some(tab) = self.tabs.get_mut(self.active_tab) else {
            return;
        };
        let id = tab.id;
        let shown = tab.scene.shows_a_live_map();
        let map = &mut tab.scene.live_map;
        map.after_a_message(shown, only_a_look);
        #[cfg(not(target_arch = "wasm32"))]
        for (owner, source, tiles) in map.take_new_wishes(shown, Instant::now(), LOOK_EVERY) {
            crate::plugin::v4_support::publish_map_tiles_wanted(&owner, id, source, tiles);
        }
    }

    pub(super) fn live_map_look(&self) -> Subscription<Message> {
        match self.tabs.get(self.active_tab) {
            Some(tab) if tab.scene.live_map.wants_another_look() => {
                super::view::every(LOOK_EVERY).map(|_| Message::Background(BackgroundMsg::LiveMapLook))
            }
            _ => Subscription::none(),
        }
    }

    fn set_geo_map(&mut self, tab: usize, mode: GeoMapMode) {
        let scene = &self.tabs[tab].scene;
        if mode == scene.geo_map_mode() {
            return;
        }
        if mode.is_on() && scene.geo_data().is_none() {
            self.command_line.push_error(
                crate::t!("GEOMAP: the drawing has no geographic location yet. Set one with GEOGRAPHICLOCATION.").as_ref(),
            );
            return;
        }
        let is_offered = scene.live_map.source(mode).is_some();
        let on_a_sheet = scene.session.current_layout != "Model";
        if on_a_sheet && scene.session.active_viewport.is_none() {
            self.command_line
                .push_error(crate::t!("GEOMAP: step into a viewport first; the map is set per viewport.").as_ref());
            return;
        }
        if on_a_sheet {
            self.push_undo_snapshot(tab, "GEOMAP");
        }
        self.tabs[tab].scene.set_geo_map_mode(mode);
        self.tabs[tab].dirty = true;
        if mode.is_on() && !is_offered {
            self.command_line.push_info(
                crate::t!("GEOMAP: no loaded plugin offers this map for the place of this drawing yet. It shows as soon as one does.").as_ref(),
            );
        }
    }
}

pub(super) fn notice<'a>(notice: MapNotice, above_the_command_line: f32) -> Element<'a, Message> {
    let line = |words: String| text(words).size(TEXT_SIZE);
    let troubles = notice.troubles.into_iter().map(|words| line(words).into());
    let credits = notice.credits.into_iter().filter(|words| !words.is_empty()).map(|words| line(words).into());
    let lines = column(troubles.chain(credits)).align_x(iced::Alignment::End);
    let plate = container(lines).padding([1.0, 5.0]).style(|theme: &iced::Theme| {
        let background = theme.palette().background.base;
        container::Style {
            text_color: Some(background.text),
            background: Some(background.color.scale_alpha(0.7).into()),
            border: iced::border::rounded(2.0),
            ..Default::default()
        }
    });
    container(plate)
        .padding(iced::Padding { bottom: above_the_command_line + MARGIN, right: MARGIN, ..Default::default() })
        .align_right(Fill)
        .align_bottom(Fill)
        .into()
}

fn start_geomap(app: &mut OpenCADStudio, command: &str, tab: usize) -> Option<Task<Message>> {
    let answer = command.split_whitespace().nth(1).unwrap_or_default().to_ascii_uppercase();
    match CHOICES.iter().find(|(_, word, _)| *word == answer) {
        Some((_, _, mode)) => app.set_geo_map(tab, *mode),
        None => app
            .command_line
            .push_error(crate::t!("GEOMAP: expected Aerial, Road, Hybrid or Off.").as_ref()),
    }
    Some(app.finish_dispatch(command))
}

inventory::submit!(super::commands::AppCommandPrefix {
    prefix: "GEOMAP ",
    start: start_geomap,
});

inventory::submit!(crate::command::CommandStart::new(&["GEOMAP"], || {
    let choices = CHOICES.iter().map(|(shown, word, _)| (*shown, *word, None)).collect();
    Box::new(crate::command::KeywordCommand::new("GEOMAP", "GEOMAP  [Aerial / Road / Hybrid / oFf]:", choices))
}));

#[cfg(test)]
mod tests {
    use super::*;
    use document::{EntityType, Handle};
    use ocs_plugin_api::host::GeoLocation;

    fn run(app: &mut OpenCADStudio, command: &str) {
        let answer = app.automation_op(&serde_json::json!({ "op": "run", "cmd": command }).to_string());
        assert_eq!(answer["ok"], true, "{command}: {answer}");
    }

    fn mode(app: &OpenCADStudio) -> GeoMapMode {
        app.tabs[app.active_tab].scene.geo_map_mode()
    }

    fn sheet_viewports(app: &OpenCADStudio) -> Vec<(Handle, GeoMapMode)> {
        let document = &app.tabs[app.active_tab].scene.session.document;
        let viewports = document.entities().filter_map(|entity| match entity {
            EntityType::Viewport(viewport) if viewport.id != 1 => Some(viewport.common.handle),
            _ => None,
        });
        viewports.map(|viewport| (viewport, GeoMapMode::of_viewport(document, viewport))).collect()
    }

    #[test]
    fn every_viewport_keeps_its_own_map_in_a_saved_drawing() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let _ = app.dispatch_command("GEOMAP AERIAL");
        assert_eq!(mode(&app), GeoMapMode::OFF, "the drawing has no location");

        let location = GeoLocation {
            coordinate_system: "EPSG:28992".into(),
            design_point: [105_000.0, 425_000.0, 0.0],
            reference_point: [105_000.0, 425_000.0, 0.0],
            north_direction: [0.0, 1.0],
        };
        let tab = app.active_tab;
        crate::app::plugin_host::HostSession::new(&mut app, tab).set_geo_location(&location).unwrap();
        run(&mut app, "GEOMAP AERIAL");
        assert_eq!(mode(&app), GeoMapMode::AERIAL);

        run(&mut app, "TILEMODE 0");
        run(&mut app, "MVIEW 10,10 90,90");
        run(&mut app, "MVIEW 110,10 190,90");
        let viewports = sheet_viewports(&app);
        let [.., (left, _), (right, _)] = viewports[..] else { panic!("two viewports: {viewports:?}") };
        for (viewport, command) in [(left, "GEOMAP ROAD"), (right, "GEOMAP HYBRID"), (right, "GEOMAP OFF")] {
            app.tabs[tab].scene.session.active_viewport = Some(viewport);
            run(&mut app, command);
        }
        app.tabs[tab].scene.session.active_viewport = None;
        let set = sheet_viewports(&app);
        assert!(set.contains(&(left, GeoMapMode::ROAD)) && set.contains(&(right, GeoMapMode::OFF)), "{set:?}");

        for kind in ["dwg", "dxf"] {
            let path = std::env::temp_dir().join(format!("ocs_geomap_{}.{kind}", std::process::id()));
            for op in ["save", "open"] {
                let answer = app.automation_op(&serde_json::json!({ "op": op, "path": path }).to_string());
                assert_eq!(answer["ok"], true, "{kind} {op}: {answer}");
            }
            assert_eq!(sheet_viewports(&app), set, "{kind}");
            run(&mut app, "TILEMODE 1");
            assert_eq!(mode(&app), GeoMapMode::AERIAL, "{kind}");
            let _ = std::fs::remove_file(path);
        }
    }
}
