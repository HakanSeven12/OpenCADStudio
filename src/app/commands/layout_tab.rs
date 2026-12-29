//! The contextual "Layout" ribbon tab: it shows while a layout is current.
//! Its own tools (`_LAYOUTTAB <action>`) start MVIEW on one of its options
//! and switch the display lock and VPMAX; the rest run plain commands.

use super::*;
use crate::modules::layout::VERB;
use crate::ui::ribbon::layout_tab::LayoutTab;

impl OpenCADStudio {
    /// Show the Layout tab while a layout is current (and no block is
    /// edited), with its switches as they stand.
    pub(in crate::app) fn sync_layout_tab(&mut self, blocked: bool) {
        let state = self
            .tabs
            .get(self.active_tab)
            .filter(|tab| !blocked && !tab.is_start && tab.scene.session.current_layout != "Model")
            .map(|tab| {
                let document = &tab.scene.session.document;
                LayoutTab {
                    locked: self.tab_viewports_locked(self.active_tab),
                    maximized: tab
                        .vpmax_state
                        .as_ref()
                        .is_some_and(|saved| saved.is_live(document)),
                    in_viewport: tab.scene.session.active_viewport.is_some(),
                }
            });
        self.ribbon.set_layout_context(state.is_some());
        crate::ui::ribbon::layout_tab::set(state);
    }

    /// The layout's side toolbar shows while the Layout tab's panels, which
    /// hold the same tools, are out of view.
    pub(in crate::app) fn paper_toolbar_shown(&self) -> bool {
        self.prefs.ribbon_closed
            || self.clean_screen_saved.clean_screen
            || !self.ribbon.layout_panels_shown()
    }

    /// The viewports the tab's Lock acts on: the one entered or the selected
    /// ones, else all of the layout's.
    fn tab_viewports(&self, i: usize) -> Vec<document::Handle> {
        let scene = &self.tabs[i].scene;
        let picked = scene.lockable_viewports();
        if picked.is_empty() {
            scene.paper_viewport_handles().2.to_vec()
        } else {
            picked
        }
    }

    fn tab_viewports_locked(&self, i: usize) -> bool {
        let document = &self.tabs[i].scene.session.document;
        let viewports = self.tab_viewports(i);
        !viewports.is_empty()
            && viewports.iter().all(|handle| {
                matches!(
                    document.get_entity(*handle),
                    Some(document::EntityType::Viewport(vp)) if vp.status.locked
                )
            })
    }
}

/// `_LAYOUTTAB <action>`: the Layout tab's own tools.
fn start_layouttab_args(
    app: &mut OpenCADStudio,
    command_text: &str,
    i: usize,
) -> Option<Task<Message>> {
    if app.tabs[i].scene.session.current_layout == "Model" {
        return Some(Task::none());
    }
    let action = command_text[VERB.len()..].trim().to_ascii_uppercase();
    match action.as_str() {
        "LOCK" => {
            let handles = app.tab_viewports(i);
            if handles.is_empty() {
                app.command_line
                    .push_error(crate::t!("VPLOCK: no layout viewport to lock.").as_ref());
                return Some(Task::none());
            }
            let lock = !app.tab_viewports_locked(i);
            app.apply_property_op(i, "VPLOCK", &handles, |app, handle| {
                if let Some(document::EntityType::Viewport(vp)) =
                    app.tabs[i].scene.session.document.get_entity_mut(handle)
                {
                    vp.status.locked = lock;
                }
            });
            Some(Task::none())
        }
        "MAXIMIZE" => {
            let tab = &app.tabs[i];
            let maximized = tab
                .vpmax_state
                .as_ref()
                .is_some_and(|saved| saved.is_live(&tab.scene.session.document));
            if maximized {
                return app.dispatch_families("VPMIN", i);
            }
            let scene = &tab.scene;
            let picked = scene
                .layout_viewport_handles()
                .into_iter()
                .find(|handle| scene.session.selection_set.selected.contains(handle));
            super::view::maximize_viewport(app, i, picked)
        }
        // MVIEW, answered with the option.
        option => {
            let option = option.strip_prefix("VIEWPORT ")?.trim().to_string();
            let start = app.dispatch_families("MVIEW", i).unwrap_or_else(Task::none);
            if app.tabs[i].active_cmd.is_none() {
                return Some(start);
            }
            let answer = app.feed_active_cmd(&option);
            Some(Task::batch([start, answer]))
        }
    }
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "_LAYOUTTAB ",
    start: start_layouttab_args,
});

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::OpenCADStudio;
    use crate::ui::messages::LayoutMsg;
    use crate::ui::ribbon::layout_tab::lit;

    fn app() -> OpenCADStudio {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let _ = app.update(Message::Noop);
        app
    }

    fn go_to(app: &mut OpenCADStudio, layout: &str) {
        let _ = app.update(Message::Layout(LayoutMsg::Switch(layout.to_string())));
        let _ = app.update(Message::Noop);
        assert_eq!(
            app.tabs[app.active_tab].scene.session.current_layout,
            layout
        );
    }

    fn viewports(app: &OpenCADStudio) -> Vec<document::Handle> {
        app.tabs[app.active_tab].scene.layout_viewport_handles()
    }

    fn click(app: &mut OpenCADStudio, command: &str) {
        let _ = app.dispatch_ribbon_command(command);
        let _ = app.update(Message::Noop);
    }

    fn image(app: &mut OpenCADStudio) -> document::Handle {
        let i = app.active_tab;
        let image = document::entities::RasterImage::new(
            "img.png",
            document::types::Vector3::ZERO,
            100.0,
            50.0,
        );
        let handle = app.tabs[i]
            .scene
            .session
            .document
            .add_entity(document::EntityType::RasterImage(Box::new(image)))
            .expect("entity added");
        app.tabs[i].scene.bump_geometry();
        handle
    }

    fn select(app: &mut OpenCADStudio, handles: &[document::Handle]) {
        let i = app.active_tab;
        app.tabs[i]
            .scene
            .replace_selection(handles.iter().copied().collect());
        let _ = app.update(Message::Noop);
    }

    #[test]
    fn the_tab_shows_while_a_layout_is_current() {
        let mut app = app();
        let before = app.ribbon.tab_state("layout").0;
        assert!(!app.ribbon.tab_state("layout").1);
        go_to(&mut app, "Layout1");
        assert_eq!(app.ribbon.tab_state("layout"), ("layout", true));
        // Another tab picked in the layout stays picked.
        app.ribbon.select_by_id("annotate");
        let _ = app.update(Message::Noop);
        assert_eq!(app.ribbon.tab_state("layout"), ("annotate", true));
        app.ribbon.select_by_id("layout");
        go_to(&mut app, "Model");
        assert_eq!(app.ribbon.tab_state("layout"), (before, false));
    }

    #[test]
    fn it_never_returns_to_a_contextual_tab_that_is_gone() {
        let mut app = app();
        let before = app.ribbon.tab_state("layout").0;
        let picture = image(&mut app);
        select(&mut app, &[picture]);
        assert_eq!(app.ribbon.tab_state("image_tab"), ("image_tab", true));
        go_to(&mut app, "Layout1");
        assert_eq!(app.ribbon.tab_state("layout"), ("layout", true));
        select(&mut app, &[]);
        go_to(&mut app, "Model");
        assert_eq!(app.ribbon.tab_state("layout"), (before, false));

        // An Image tab opened over the Layout tab, left with the layout.
        go_to(&mut app, "Layout1");
        select(&mut app, &[picture]);
        assert_eq!(app.ribbon.tab_state("image_tab").0, "image_tab");
        go_to(&mut app, "Model");
        select(&mut app, &[]);
        assert_eq!(app.ribbon.tab_state("layout"), (before, false));
    }

    #[test]
    fn a_hidden_tab_is_not_brought_forward() {
        // The hidden tab goes into the workspace in use.
        let _file = crate::app::update::customization_file_lock();
        let _ = crate::ui::cui::store::save_user(&Default::default());
        let mut app = app();
        let before = app.ribbon.tab_state("layout").0;
        let mut layout = app.ribbon.layout().clone();
        layout.hidden_tabs.insert("layout".into());
        app.ribbon.set_layout(layout);
        go_to(&mut app, "Layout1");
        assert_eq!(app.ribbon.tab_state("layout").0, before);
        let _ = crate::ui::cui::store::save_user(&Default::default());
    }

    #[test]
    fn the_side_toolbar_shows_while_the_panels_do_not() {
        let mut app = app();
        go_to(&mut app, "Layout1");
        assert!(!app.paper_toolbar_shown());
        app.ribbon.select_by_id("annotate");
        assert!(app.paper_toolbar_shown());
        app.ribbon.select_by_id("layout");
        assert!(!app.paper_toolbar_shown());
        app.prefs.ribbon_closed = true;
        assert!(app.paper_toolbar_shown());
        app.prefs.ribbon_closed = false;
        app.ribbon
            .set_minimize_to(crate::ui::ribbon::MinimizePref::Tabs);
        assert!(app.paper_toolbar_shown());
    }

    #[test]
    fn viewport_tools_start_mview_on_their_option() {
        let mut app = app();
        go_to(&mut app, "Layout1");
        let had = viewports(&app).len();
        click(&mut app, "_LAYOUTTAB VIEWPORT POLYGONAL");
        let i = app.active_tab;
        let command = app.tabs[i].active_cmd.as_ref().expect("MVIEW runs");
        assert_eq!(command.name(), "MVIEW");
        let polygonal = command.prompt();
        click(&mut app, "MVIEW");
        let rectangular = app.tabs[i]
            .active_cmd
            .as_ref()
            .expect("MVIEW runs")
            .prompt();
        assert_ne!(polygonal, rectangular);
        click(&mut app, "_LAYOUTTAB VIEWPORT FIT");
        assert!(app.tabs[i].active_cmd.is_none(), "Fit needs no point");
        assert_eq!(viewports(&app).len(), had + 1);
    }

    #[test]
    fn lock_switches_the_picked_viewports_or_all_of_them() {
        let mut app = app();
        go_to(&mut app, "Layout1");
        while viewports(&app).len() < 2 {
            click(&mut app, "_LAYOUTTAB VIEWPORT FIT");
        }
        let all = viewports(&app);
        let locked = |app: &OpenCADStudio| -> usize {
            let document = &app.tabs[app.active_tab].scene.session.document;
            all.iter()
                .filter(|handle| {
                    matches!(
                        document.get_entity(**handle),
                        Some(document::EntityType::Viewport(vp)) if vp.status.locked
                    )
                })
                .count()
        };
        select(&mut app, &all[..1]);
        click(&mut app, "_LAYOUTTAB LOCK");
        assert_eq!(locked(&app), 1);
        select(&mut app, &[]);
        assert!(!lit("_LAYOUTTAB LOCK"));
        click(&mut app, "_LAYOUTTAB LOCK");
        assert_eq!(locked(&app), all.len());
        assert!(lit("_LAYOUTTAB LOCK"));
        app.automation_op(r#"{"op":"undo"}"#);
        assert_eq!(locked(&app), 1, "one undo step");
    }

    #[test]
    fn maximize_goes_there_and_back() {
        let mut app = app();
        go_to(&mut app, "Layout1");
        if viewports(&app).is_empty() {
            click(&mut app, "_LAYOUTTAB VIEWPORT FIT");
        }
        let one = viewports(&app)[0];
        select(&mut app, &[one]);
        click(&mut app, "_LAYOUTTAB MAXIMIZE");
        assert!(lit("_LAYOUTTAB MAXIMIZE"));
        click(&mut app, "_LAYOUTTAB MAXIMIZE");
        assert!(!lit("_LAYOUTTAB MAXIMIZE"));
    }

    #[test]
    fn maximize_takes_the_selected_viewport() {
        let mut app = app();
        go_to(&mut app, "Layout1");
        while viewports(&app).len() < 2 {
            click(&mut app, "_LAYOUTTAB VIEWPORT FIT");
        }
        let entity = |app: &OpenCADStudio, handle| {
            let scene = &app.tabs[app.active_tab].scene;
            scene.session.document.get_entity(handle).cloned()
        };
        for picked in viewports(&app) {
            let before = entity(&app, picked);
            select(&mut app, &[picked]);
            click(&mut app, "_LAYOUTTAB MAXIMIZE");
            let i = app.active_tab;
            let saved = app.tabs[i].vpmax_state.as_ref().expect("maximized");
            assert_eq!(saved.handle, picked);
            click(&mut app, "_LAYOUTTAB MAXIMIZE");
            assert!(app.tabs[i].vpmax_state.is_none());
            assert!(entity(&app, picked) == before, "put back as it was");
        }
    }

    #[test]
    fn new_layout_makes_one() {
        let mut app = app();
        go_to(&mut app, "Layout1");
        let count = |app: &OpenCADStudio| app.tabs[app.active_tab].scene.layout_names().len();
        let before = count(&app);
        click(&mut app, "LAYOUT N");
        assert_eq!(count(&app), before + 1);
    }

    /// Every panel is drawn. With `OCS_LAYOUT_TAB_CAPTURES` set to a folder
    /// it also saves the ribbon as a picture, in Portuguese, for a look.
    #[test]
    fn the_tab_draws_its_panels() {
        let folder = std::env::var_os("OCS_LAYOUT_TAB_CAPTURES").map(std::path::PathBuf::from);
        crate::ui::with_headless_ui(move || {
            let mut app = app();
            go_to(&mut app, "Layout1");
            if folder.is_some() {
                crate::i18n::set_language(crate::i18n::Language::PtBr).expect("a language");
            }
            app.ribbon.set_window_size((1900.0, 700.0));
            let mut ui = iced_test::simulator::Simulator::with_size(
                iced::Settings::default(),
                (1900.0, 700.0),
                app.view_main(),
            );
            for title in ["Drawing Views", "Page Setup", "Lock", "Change Space"] {
                let label = crate::t!(title).to_string();
                assert!(ui.find(label.clone()).is_ok(), "{label} is not shown");
            }
            if let Some(folder) = &folder {
                let snapshot = ui.snapshot(&iced::Theme::Dark).expect("a snapshot");
                assert!(snapshot
                    .matches_image(folder.join("layout"))
                    .expect("written"));
            }
        });
    }
}
