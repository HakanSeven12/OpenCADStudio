#[cfg(test)]
use crate::command::SelectionGathering;
use super::*;
use crate::ui::window::alias_editor::AliasMsg;
use crate::ui::window::options::OptionsMsg;
use crate::ui::window::layout_manager::LayoutManagerMsg;
use crate::ui::window::named_parameters::NamedParametersMsg;
use crate::ui::messages::PluginMsg;
use crate::ui::messages::UpdateMsg;
use crate::ui::window::about::AboutMsg;
use crate::ui::messages::ShortcutsPanelMsg;
use crate::ui::messages::SpaceMsg;
use crate::ui::messages::RenderMenuMsg;
use crate::ui::messages::ModalKind;

mod draw_order;
mod vports;

pub(crate) use draw_order::DrawOrderCommand;
use draw_order::*;
use vports::start_vports_args;

// The system variables answered here, for HELP, the `VAR` badge and
// `SETVAR ?` (`modules::registry::VariableNames`).
inventory::submit!(crate::modules::registry::VariableNames(|| vec!["USERI", "USERR"]));

const WIKI_URL: &str = "https://github.com/HakanSeven12/OpenCADStudio/wiki";

/// The wiki page for a help topic: a system variable has a page of its own
/// (`OSMODE-System-Variable`), and so has a registered command (`LINE-Command`;
/// the `-LINE` command-line form and ribbon tokens such as `ARC_3P` share their
/// command's page). The Customize window's pages have theirs by name
/// (`Customize-Ribbon`). Anything else is searched for, and no topic opens the
/// wiki's home page.
fn help_url(topic: Option<&str>) -> String {
    let Some(topic) = topic.map(str::trim).filter(|topic| !topic.is_empty()) else {
        return WIKI_URL.to_string();
    };
    if topic.starts_with("Customize-") {
        return format!("{WIKI_URL}/{topic}");
    }
    if crate::modules::registry::is_system_variable(topic) {
        return format!("{WIKI_URL}/{}-System-Variable", topic.to_ascii_uppercase());
    }
    let names = crate::app::commands::command_names();
    let registered = |name: &str| names.iter().any(|known| known.eq_ignore_ascii_case(name));
    let bare = topic.trim_start_matches(['-', '\'', '_']);
    let base = [bare.split('_').next().unwrap_or(bare), bare]
        .into_iter()
        .find(|name| registered(name))
        .or_else(|| registered(&format!("-{bare}")).then_some(bare));
    match base {
        Some(name) => format!("{WIKI_URL}/{}-Command", name.to_ascii_uppercase()),
        None => format!(
            "https://github.com/HakanSeven12/OpenCADStudio/search?type=wikis&q={}",
            topic
                .bytes()
                .filter(u8::is_ascii_alphanumeric)
                .map(char::from)
                .collect::<String>()
        ),
    }
}

#[cfg(test)]
mod help_url_tests {
    use super::help_url;

    #[test]
    fn help_opens_the_command_page_or_searches_the_wiki() {
        assert!(help_url(None).ends_with("/wiki"));
        assert!(help_url(Some("LINE")).ends_with("/wiki/LINE-Command"));
        assert!(help_url(Some("-LAYER")).ends_with("/wiki/LAYER-Command"));
        assert!(help_url(Some("ARC_3P")).ends_with("/wiki/ARC-Command"));
        assert!(help_url(Some("-LAYOUT")).ends_with("/wiki/LAYOUT-Command"));
        assert!(help_url(Some("osmode")).ends_with("/wiki/OSMODE-System-Variable"));
        assert!(help_url(Some("Customize-Ribbon")).ends_with("/wiki/Customize-Ribbon"));
        assert!(help_url(Some("NOSUCHTOPIC")).ends_with("search?type=wikis&q=NOSUCHTOPIC"));
    }
}

/// A paper-per-model scale as the command line shows it: `1:50` or `2.00:1`.
fn viewport_scale_text(scale: f64) -> String {
    if scale.is_finite() && scale > 0.0 && scale < 1.0 {
        format!("1:{}", crate::entities::common::format_decimal(
            (1.0e4 / scale).round() / 1.0e4,
        ))
    } else if scale.is_finite() && scale > 0.0 {
        format!("{scale:.2}:1")
    } else {
        "?".to_string()
    }
}

/// Parse a `VPSCALE` value into a paper-to-model factor (paper units per
/// model unit). Accepts ratios (`1:50`, `2:1`) and bare factors (`0.02`).
///
/// A ratio is a sheet scale, like the standard scales of the list: it is
/// converted with `sheet_unit`, the paper units in one drawing unit
/// ([`crate::scene::Scene::default_scale_unit_factor`]). Left raw, a metre
/// drawing's 1:40 came out a thousand times away from its 1:50. A bare number
/// is the factor itself, as `ZOOM nXP` takes it.
fn parse_viewport_scale(value: &str, sheet_unit: f64) -> Option<f64> {
    let text = value.trim();
    if text.is_empty() || text.eq_ignore_ascii_case("?") {
        return None;
    }
    if let Some((paper, drawing)) = crate::scene::Scene::parse_scale_name_ratio(text) {
        if paper > 0.0 && drawing > 0.0 {
            let factor = paper / drawing * sheet_unit;
            if factor.is_finite() && factor > 0.0 {
                return Some(factor);
            }
        }
    }
    let factor =
        crate::entities::entry::parse_entry(text, crate::entities::entry::EntryKind::Scalar)
            .ok()?;
    if factor > 0.0 {
        Some(factor)
    } else {
        None
    }
}

/// Human-facing report of the scale a viewport is currently displaying at.
fn describe_viewport_scale(scene: &crate::scene::Scene, handle: document::Handle) -> String {
    let Some(factor) = scene.viewport_effective_scale(handle) else {
        return crate::t!("VPSCALE: the viewport is gone.").to_string();
    };
    let named = scene
        .scale_list()
        .into_iter()
        .find(|(_, _, listed)| (listed - factor).abs() <= 1.0e-6 * factor)
        .map(|(name, _, _)| name);
    // A sheet scale, as the names are: 1:50 in a metre drawing too.
    let factor = factor / scene.default_scale_unit_factor();
    let at = named
        .map(|name| format!("{name} ({})", viewport_scale_text(factor)))
        .unwrap_or_else(|| format!("custom {}", viewport_scale_text(factor)));
    crate::tf!("VPSCALE: viewport at {at}.").to_string()
}

// ── Draw Order: interactive command ──────────────────────────

fn start_donate(app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.command_line
        .push_info(crate::t!("Opening Patreon page...").as_ref());
    Some(crate::sys::open_url(
        "https://patreon.com/HakanSeven12",
        app.windows.main_window,
    ))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["DONATE"],
    start_donate
));

fn start_webversion(app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.command_line
        .push_info(crate::t!("Opening OCS Web...").as_ref());
    Some(crate::sys::open_url(
        "https://hakanseven12.github.io/OpenCADStudio/",
        app.windows.main_window,
    ))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["WEBVERSION"],
    start_webversion
));

/// ── DWGPROPS — Drawing Properties dialog ─────────────────────
fn start_dwgprops(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.open_drawing_properties();
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["DWGPROPS", "DWGPROP"],
    start_dwgprops
));

fn start_geographiclocation(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.open_geographic_location();
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["GEOGRAPHICLOCATION"],
    start_geographiclocation
));

fn start_report(app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    // Pre-fill the GitHub issue body with version + platform so
    // reports arrive with the basics already filled in. The rule
    // is `***`: text typed right above a `---` line turns into a
    // Markdown heading.
    let body = format!(
        "<!-- Describe the issue and the steps to reproduce it. -->\n\n\n\
         ***\n- Open CAD Studio: v{}\n- Revision: {} ({}, {})\n- Platform: {}\n",
        env!("OCS_FULL_VERSION"),
        env!("OCS_GIT_REV"),
        env!("OCS_COMMIT_DATE"),
        env!("OCS_BUILD_PROFILE"),
        crate::sys::platform_info(),
    );
    let url = format!(
        "https://github.com/HakanSeven12/OpenCADStudio/issues/new?body={}",
        crate::sys::percent_encode(&body)
    );
    app.command_line
        .push_info(crate::t!("Opening feedback page...").as_ref());
    Some(crate::sys::open_url(&url, app.windows.main_window))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["REPORT"],
    start_report
));

fn start_about(_app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    Some(Task::done(Message::About(AboutMsg::Open)))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["ABOUT"],
    start_about
));

/// The right-click menu at the cursor: bound to a key, a menu without
/// leaving the drawing.
fn start_popmenu(app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    // The right-click menu at the cursor, as a right-click with nothing
    // running shows it.
    let i = app.active_tab;
    // Before the pointer was ever over the drawing there is no place for it.
    let Some(at) = app.tabs[i].scene.selection.borrow().input.last_move_pos else {
        return Some(Task::none());
    };
    app.tabs[i].scene.selection.borrow_mut().menu.open(at);
    app.note_object_menus();
    app.command_line.collapse_overlay_lines();
    Some(app.unfocus_widgets())
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["POPMENU"],
    start_popmenu
));

/// The check the program makes at start, on request: the notice
/// when a newer release is out, a line saying so when not.
fn start_checkforupdates(app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    if cfg!(target_arch = "wasm32") {
        app.command_line
            .push_output(&crate::tr!("view", "web-always-latest"));
        return Some(Task::none());
    }
    app.command_line
        .push_info(&crate::tr!("view", "checking-for-updates"));
    Some(Task::perform(
        crate::app::update::check_for_update(app.disabled_addons()),
        |v0| Message::Update(UpdateMsg::CheckManual(v0)),
    ))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["CHECKFORUPDATES"],
    start_checkforupdates
));

fn start_plugins(_app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    Some(Task::done(Message::Plugin(PluginMsg::ManagerOpen)))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["PLUGINS", "PLUGINMANAGER", "APPLOAD"],
    start_plugins
));

fn start_changelog(app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.command_line
        .push_info(crate::t!("Opening release notes...").as_ref());
    Some(crate::sys::open_url(
        "https://github.com/HakanSeven12/OpenCADStudio/releases",
        app.windows.main_window,
    ))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["CHANGELOG"],
    start_changelog
));

/// ── ALIASEDIT — command-alias editor ───────────────────────────
/// Opens the command-alias table editor (ocad.pgp). Keyboard
/// key-bindings are edited separately via CUI (below).
fn start_aliasedit(_app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    Some(Task::done(Message::Alias(AliasMsg::EditorOpen)))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["ALIASEDIT"],
    start_aliasedit
));

/// ── CUI — keyboard shortcut / key-binding editor ───────────────
fn start_cui(app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    Some(app.open_customize(None))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["CUI"],
    start_cui
));

/// ── OPTIONS / OP — the preferences dialog ──────────────────────
/// Both names were registered for autocomplete but never dispatched,
/// so typing either one answered "Unknown command" and the dialog
/// could only be reached from the button on the start page.
fn start_options(_app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    Some(Task::done(Message::Options(OptionsMsg::Open)))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["OPTIONS", "OP"],
    start_options
));

fn start_parametersclose(app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    if app.tabs[app.active_tab]
        .active_block_edit_session()
        .is_some()
        && app.panels_shown.show_parameters_manager
    {
        return Some(
            app.dock_set_open(crate::ui::dock::PanelId::ParametersManager, false),
        );
    }
    if app.focus_dialog(crate::app::ModalKind::NamedParameters) {
        app.active_modal = None;
        app.named_parameter_editor_rows.clear();
        app.reset_modal_geometry();
    }
    Some(Task::none())
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["PARAMETERSCLOSE"],
    start_parametersclose
));

/// ── Layout Manager GUI ─────────────────────────────────────────
fn start_layoutmanager(_app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    Some(Task::done(Message::LayoutManager(LayoutManagerMsg::Open)))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["LAYOUTMANAGER", "LAYOUTPANEL"],
    start_layoutmanager
));

/// How far the model's plan view is turned, in radians as VIEWTWIST counts
/// them; 0 for a view that is not a plan view.
pub(in crate::app) fn plan_twist(scene: &crate::scene::Scene) -> f64 {
    let camera = scene.view_state.camera.borrow();
    let plan = (camera.rotation * glam::Vec3::Z).z > 1.0 - 1e-6;
    let twist = -f64::from(camera.roll());
    // The camera keeps the turn in single precision: no turn reads as none.
    if plan && twist.abs() > 1e-6 {
        twist
    } else {
        0.0
    }
}

/// ── Layout / viewport ──────────────────────────────────────────
fn start_mview(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::layout::mview::MviewCommand;
    if app.tabs[i].scene.session.current_layout == "Model" {
        let mut layouts = app.tabs[i].scene.layout_names();
        layouts.retain(|name| name != "Model");
        if layouts.is_empty() {
            app.command_line
                .push_error(crate::t!("MVIEW: switch to a paper space layout first.").as_ref());
        } else {
            let new_cmd = MviewCommand::from_model(layouts, plan_twist(&app.tabs[i].scene));
            app.command_line.push_info(&new_cmd.prompt());
            app.tabs[i].active_cmd = Some(Box::new(new_cmd));
        }
    } else {
        let scene = &app.tabs[i].scene;
        let layout = scene.session.current_layout.clone();
        let views = scene.session.document.views.iter().cloned().collect();
        let new_cmd = MviewCommand::new(layout, scene.mview_paper_bounds(), views)
            .with_scales(scene.mview_scales(), scene.default_scale_unit_factor());
        app.command_line.push_info(&new_cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["MVIEW"],
    start_mview
));

/// MVSETUP — sheet border in model space, viewports on a layout.
fn start_mvsetup(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let scene = &mut app.tabs[i].scene;
    let target = (scene.session.current_layout == "Model").then(|| {
        scene
            .layout_names()
            .into_iter()
            .find(|name| name != "Model")
            .unwrap_or_else(|| "Layout1".to_string())
    });
    // The sheet MVSETUP lays viewports out on: the layout it
    // switches to from model space, or the current one.
    let current = target
        .clone()
        .map(|name| std::mem::replace(&mut scene.session.current_layout, name));
    let paper_bounds = scene
        .printable_area_limits()
        .or_else(|| scene.paper_limits())
        .unwrap_or(((0.0, 0.0), (297.0, 210.0)));
    if let Some(current) = current {
        scene.session.current_layout = current;
    }
    use crate::modules::layout::mvsetup::MvsetupCommand;
    let command = MvsetupCommand::new(target, paper_bounds);
    app.command_line.push_info(&command.prompt());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["MVSETUP"],
    start_mvsetup
));

/// ── ALIGNSPACE — line a viewport's view up with the sheet: model
/// points picked inside the viewport land on paper points
/// picked on the sheet (#3132).
fn start_alignspace(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let scene = &app.tabs[i].scene;
    if scene.session.current_layout == "Model" {
        app.command_line.push_error(
            crate::t!("ALIGNSPACE: switch to a paper layout first.").as_ref(),
        );
        return Some(Task::none());
    }
    let viewport = scene
        .session.active_viewport
        .or_else(|| {
            scene.session.selection_set.selected.iter().copied().find(|handle| {
                // The sheet viewport is told by the layout's stored order, not
                // by its number: some drawings number it 2.
                matches!(
                    scene.session.document.get_entity(*handle),
                    Some(document::EntityType::Viewport(_))
                ) && !scene.is_sheet_viewport_handle(*handle)
            })
        })
        .or_else(|| scene.first_user_viewport());
    let Some(viewport) = viewport.filter(|&vp| {
        scene.viewport_frame(vp).is_some_and(|frame| !frame.locked)
    }) else {
        app.command_line.push_error(
            crate::t!("ALIGNSPACE: no unlocked plan-view viewport to align.")
                .as_ref(),
        );
        return Some(Task::none());
    };
    use crate::modules::layout::alignspace::AlignSpacePointsCommand;
    let command = AlignSpacePointsCommand::model();
    app.command_line.push_info(&command.prompt());
    app.tabs[i].active_cmd = Some(Box::new(command));
    app.pending.alignspace_pending = Some((viewport, Vec::new()));
    if app.tabs[i].scene.session.active_viewport != Some(viewport) {
        app.viewport_switch_keeps_command = true;
        return Some(Task::done(Message::Space(SpaceMsg::EnterViewport(viewport))));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["ALIGNSPACE"],
    start_alignspace
));

/// ── MSPACE / PSPACE ───────────────────────────────────────────
/// They switch at once: what follows on the same line draws in the new space.
fn start_mspace(app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    Some(app.update(Message::Space(SpaceMsg::MspaceCommand)))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["MSPACE"],
    start_mspace
));

fn start_pspace(app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    Some(app.update(Message::Space(SpaceMsg::PspaceCommand)))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["PSPACE"],
    start_pspace
));

/// ── VPMAX / VPMIN — enlarge the active viewport and put it back ──
/// The viewport grows to the printable area at its scale, with the model
/// where it was on the sheet (in a perspective view, the target's plane),
/// and VPMAX works inside it; a viewport clipped by a polygon shows the
/// whole area meanwhile. VPMIN puts back its rectangle, its clipping, its
/// whole view and its annotation scale and returns to the sheet. Both drop
/// the selection, as a change of space does. Each drawing keeps its own.
fn start_vpmax(app: &mut OpenCADStudio, _command_text: &str, i: usize) -> Option<Task<Message>> {
    maximize_viewport(app, i, None)
}

/// Maximizes the viewport the cursor works in, else `picked`, else the
/// layout's first one.
pub(in crate::app) fn maximize_viewport(
    app: &mut OpenCADStudio,
    i: usize,
    picked: Option<document::Handle>,
) -> Option<Task<Message>> {
    if app.tabs[i].scene.session.current_layout == "Model" {
        app.command_line
            .push_error(crate::t!("VPMAX: switch to a paper layout first.").as_ref());
        return Some(Task::none());
    }
    // A viewport maximized in a layout since deleted, or taken away by an
    // undo, no longer holds VPMAX back.
    let tab = &mut app.tabs[i];
    if tab
        .vpmax_state
        .as_ref()
        .is_some_and(|saved| !saved.is_live(&tab.scene.session.document))
    {
        tab.vpmax_state = None;
    }
    if app.tabs[i].vpmax_state.is_some() {
        app.command_line
            .push_error(crate::t!("VPMAX: a viewport is already maximized.").as_ref());
        return Some(Task::none());
    }
    let scene = &app.tabs[i].scene;
    let Some((layout, _)) = scene
        .session
        .find_layout(|name| name == scene.session.current_layout)
    else {
        app.command_line
            .push_error(crate::t!("VPMAX: switch to a paper layout first.").as_ref());
        return Some(Task::none());
    };
    let active = scene.session.active_viewport;
    let Some(handle) = active.or(picked).or_else(|| scene.first_user_viewport()) else {
        app.command_line.push_error(
            crate::t!("VPMAX: this layout has no viewport to maximize.").as_ref(),
        );
        return Some(Task::none());
    };
    let Some(document::EntityType::Viewport(vp)) = scene.session.document.get_entity(handle)
    else {
        app.command_line
            .push_error(crate::t!("VPMAX: the active viewport is gone.").as_ref());
        return Some(Task::none());
    };
    // VPMIN puts back the viewport as it is now.
    let before = vp.clone();
    let annotation_scale = scene.session.document.viewport_annotation_scale(handle);
    // Work inside the viewport, entered as a double click enters it, which
    // first pins a view that frames itself, so its scale is the one shown.
    // From inside, what the cursor marked over the old rectangle goes, and
    // the view is pinned again: an undo inside the viewport may have put
    // back one that the sheet frames by itself.
    let task = if active == Some(handle) {
        app.reset_space_interaction_state();
        app.tabs[i].scene.normalize_active_viewport_view();
        Task::none()
    } else {
        app.update_space(SpaceMsg::EnterViewport(handle))
    };
    // Entering keeps the selection for a command that goes on in the
    // viewport; VPMAX has none, so nothing stays selected.
    app.tabs[i].scene.session.deselect_all();
    app.refresh_properties();
    let scene = &app.tabs[i].scene;
    let Some(document::EntityType::Viewport(vp)) = scene.session.document.get_entity(handle) else {
        return Some(task);
    };
    let scale =
        crate::scene::vp_effective_scale(vp.custom_scale, vp.view_height, vp.height);
    let ((x0, y0), (x1, y1)) = scene
        .printable_area_limits()
        .unwrap_or(((0.0, 0.0), (297.0, 210.0)));
    let (uw, uh) = ((x1 - x0).max(1.0), (y1 - y0).max(1.0));
    let center = document::types::Vector3::new(x0 + uw / 2.0, y0 + uh / 2.0, 0.0);
    // A viewport clipped by a polygon shows the whole printable area while
    // maximized; VPMIN clips it again.
    if let Some(document::EntityType::Viewport(vp)) =
        app.tabs[i].scene.session.document.get_entity_mut(handle)
    {
        vp.status.non_rectangular_clipping = false;
    }
    app.tabs[i]
        .scene
        .resize_viewport_keeping_model(handle, center, uw, uh);
    app.tabs[i].scene.epochs.camera_generation += 1;
    app.tabs[i].vpmax_state = Some(crate::app::VpMaxState {
        layout,
        handle,
        viewport: before,
        annotation_scale,
        scale,
    });
    app.command_line.push_output(
        crate::tf!(
            "VPMAX: viewport maximized to {uw:.1}×{uh:.1} at scale {}.",
            viewport_scale_text(scale)
        )
        .as_ref(),
    );
    Some(task)
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["VPMAX", "-VPMAX"],
    start_vpmax
));

/// Back on the sheet, as PSPACE returns to it. Leaving the viewport drops
/// what the cursor marked; already on the sheet, that goes here.
fn return_to_the_sheet(app: &mut OpenCADStudio, i: usize) -> Task<Message> {
    if app.tabs[i].scene.session.active_viewport.is_none() {
        app.reset_space_interaction_state();
    }
    app.update_space(SpaceMsg::ExitViewport)
}

fn start_vpmin(app: &mut OpenCADStudio, _command_text: &str, i: usize) -> Option<Task<Message>> {
    let tab = &app.tabs[i];
    let Some(saved) = tab.vpmax_state.as_ref() else {
        app.command_line
            .push_error(crate::t!("VPMIN: no viewport is maximized.").as_ref());
        return Some(Task::none());
    };
    let session = &tab.scene.session;
    let live = saved.is_live(&session.document);
    let in_its_layout = session
        .find_layout(|name| name == session.current_layout)
        .is_some_and(|(layout, _)| layout == saved.layout);
    if live && !in_its_layout {
        let name = match session.document.objects.get(&saved.layout) {
            Some(document::objects::ObjectType::Layout(layout)) => layout.name.clone(),
            _ => String::new(),
        };
        app.command_line.push_error(
            crate::tf!(
                "VPMIN: return to layout '{}' before restoring the viewport.",
                name
            )
            .as_ref(),
        );
        return Some(Task::none());
    }
    let Some(saved) = app.tabs[i].vpmax_state.take() else {
        return Some(Task::none());
    };
    let viewport = if live {
        app.tabs[i]
            .scene
            .session
            .document
            .get_entity_mut(saved.handle)
    } else {
        None
    };
    let Some(document::EntityType::Viewport(vp)) = viewport else {
        // An undo took the viewport away, or its layout went. In its layout
        // VPMIN still ends on the sheet.
        app.command_line
            .push_error(crate::t!("VPMIN: the maximized viewport is gone.").as_ref());
        let task = if in_its_layout {
            return_to_the_sheet(app, i)
        } else {
            Task::none()
        };
        return Some(task);
    };
    // The rectangle and the whole view as they were before VPMAX: what was
    // zoomed, panned, turned or clipped while maximized goes, and the rest
    // (lock, frozen layers) stays as it is now.
    let before = &saved.viewport;
    vp.center = before.center;
    vp.width = before.width;
    vp.height = before.height;
    vp.view_target = before.view_target;
    vp.view_center = before.view_center;
    vp.view_height = before.view_height;
    vp.custom_scale = before.custom_scale;
    vp.view_direction = before.view_direction;
    vp.twist_angle = before.twist_angle;
    vp.lens_length = before.lens_length;
    vp.front_clip_z = before.front_clip_z;
    vp.back_clip_z = before.back_clip_z;
    vp.status.perspective = before.status.perspective;
    vp.status.non_rectangular_clipping = before.status.non_rectangular_clipping;
    vp.status.front_clipping = before.status.front_clipping;
    vp.status.back_clipping = before.status.back_clipping;
    vp.status.front_clip_not_at_eye = before.status.front_clip_not_at_eye;
    // A scale picked while maximized also named the annotation scale, which
    // goes back with the scale. A scale deleted meanwhile is not named again.
    let doc = &mut app.tabs[i].scene.session.document;
    if doc.viewport_annotation_scale(saved.handle) != saved.annotation_scale {
        let scale = saved.annotation_scale.filter(|scale| {
            matches!(
                doc.objects.get(scale),
                Some(document::objects::ObjectType::Scale(_))
            )
        });
        match scale {
            Some(scale) => doc.set_viewport_annotation_scale(saved.handle, scale),
            None => {
                if let Some(record) =
                    doc.xrecord_mut(saved.handle, "ASDK_XREC_ANNOTATION_SCALE_INFO")
                {
                    // Also drops the record's DWG reference to the scale.
                    record.remove_by_code(340);
                }
            }
        }
    }
    app.tabs[i].scene.notify_viewport_changed(saved.handle);
    app.tabs[i].scene.epochs.camera_generation += 1;
    app.tabs[i].dirty = true;
    let task = return_to_the_sheet(app, i);
    app.command_line.push_output(
        crate::tf!(
            "VPMIN: viewport restored to {:.1}×{:.1} at scale {}.",
            before.width,
            before.height,
            viewport_scale_text(saved.scale)
        )
        .as_ref(),
    );
    Some(task)
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["VPMIN", "-VPMIN"],
    start_vpmin
));

impl OpenCADStudio {
    /// Put back, as VPMIN does, the viewport VPMAX maximized in drawing `i`
    /// when it is maximized in the layout on screen; `None` when there is no
    /// such viewport. For work on the sheet that the maximized viewport would
    /// get wrong: what it changes stays when VPMIN later puts back the
    /// viewport, and an undo would give back the maximized one.
    pub(in crate::app) fn put_back_maximized_viewport(
        &mut self,
        i: usize,
    ) -> Option<Task<Message>> {
        let tab = &self.tabs[i];
        let saved = tab.vpmax_state.as_ref()?;
        let session = &tab.scene.session;
        let here = saved.is_live(&session.document)
            && session
                .find_layout(|name| name == session.current_layout)
                .is_some_and(|(layout, _)| layout == saved.layout);
        if !here {
            return None;
        }
        start_vpmin(self, "VPMIN", i)
    }
}

/// ── VPCLIP — clip a viewport by a boundary, or delete its clip ──
/// A viewport maximized in the layout goes back first, as VPMIN puts it
/// back: the boundary is drawn over the viewport as it stays on the sheet,
/// Delete is offered for the clip it had, and an undo takes back only the
/// clip.
fn start_vpclip(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let restored = app.put_back_maximized_viewport(i);
    let command = crate::modules::layout::mview::MviewCommand::vpclip_select();
    app.command_line.push_info(&command.prompt());
    app.tabs[i].active_cmd = Some(Box::new(command));
    let task = app.finish_dispatch(command_text);
    Some(match restored {
        Some(restored) => Task::batch([restored, task]),
        None => task,
    })
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["VPCLIP"],
    start_vpclip
));

/// ── VPLAYER — per-viewport layer freeze/thaw ──────────────────
fn start_vplayer(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let scene = &app.tabs[i].scene;
    if scene.session.current_layout == "Model" {
        app.command_line.push_error(
            crate::t!("VPLAYER: switch to a paper space layout first.").as_ref(),
        );
    } else {
        use crate::modules::layout::vplayer::VplayerCommand;
        let active = scene.session.active_viewport;
        let layout = scene.layout_viewport_handles();
        if layout.is_empty() {
            app.command_line
                .push_error(crate::t!("VPLAYER: the layout has no viewport.").as_ref());
            return Some(app.finish_dispatch(command_text));
        }
        if let Some(vp_handle) = active {
        // Collect current frozen layer names for display.
        let frozen_names: Vec<String> = {
            if let Some(document::EntityType::Viewport(vp)) =
                scene.session.document.get_entity(vp_handle)
            {
                vp.frozen_layers
                    .iter()
                    .filter_map(|h| {
                        scene
                            .session.document
                            .layers
                            .iter()
                            .find(|l| l.handle == *h)
                            .map(|l| l.name.clone())
                    })
                    .collect()
            } else {
                vec![]
            }
        };
        if frozen_names.is_empty() {
            app.command_line.push_info(
                crate::t!("VPLAYER: no frozen layers in active viewport.").as_ref(),
            );
        } else {
            app.command_line.push_info(
                crate::tf!("VPLAYER: frozen layers: {}", frozen_names.join(", "))
                    .as_ref(),
            );
        }
        }
        let new_cmd = VplayerCommand::on_layout(active, layout);
        app.command_line.push_info(&new_cmd.prompt());
        app.command_line.set_step_options(new_cmd.options());
        app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["VPLAYER"],
    start_vplayer
));

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["TEXTTOFRONT", "TEXTTOBACK"],
    start_texttofront
));
inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "TEXTTOFRONT ",
    start: start_texttofront,
});
inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "TEXTTOBACK ",
    start: start_texttofront,
});

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &[
        "DRAWORDER_FRONT",
        "DRAWORDER_BACK",
        "DRAWORDER_ABOVE",
        "DRAWORDER_UNDER",
        "DRAWORDER_FORWARD",
        "DRAWORDER_BACKWARD",
        "DRAWORDER_CLEAR"
    ],
    start_draworder_front
));

fn start_vpscale_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let value = cmd
        .strip_prefix("VPSCALE")
        .map(|rest| rest.trim().to_string())
        .unwrap_or_default();
    let scene = &app.tabs[i].scene;
    if scene.session.current_layout == "Model" {
        app.command_line
            .push_error(crate::t!("VPSCALE: switch to a paper layout first.").as_ref());
    } else {
        // The entered viewport, else a picked one, else the layout's first.
        let target = scene
            .scale_target_viewport()
            .or_else(|| scene.layout_viewport_handles().into_iter().next());
        let Some(target) = target else {
            app.command_line.push_error(
                crate::t!("VPSCALE: no layout viewport to scale.").as_ref(),
            );
            return Some(Task::none());
        };
        if value.is_empty() || value == "?" {
            let report = describe_viewport_scale(&app.tabs[i].scene, target);
            app.command_line.push_output(&report);
            return Some(Task::none());
        }
        if scene.session.viewport_display_locked(target) {
            app.command_line.push_error(
                crate::t!("The viewport's display is locked; unlock it to change its scale.")
                    .as_ref(),
            );
            return Some(Task::none());
        }
        // A named scale in the drawing's own list wins; otherwise
        // accept a ratio (1:40), a sheet scale like the standard
        // ones, or a bare paper/model factor. Either goes through
        // the same path ZOOM nXP uses.
        // The picker exposes effective viewport factors, whereas
        // scale_ratio intentionally exposes the drawing's raw
        // paper/drawing units for page setups.
        let factor = scene
            .scale_list()
            .into_iter()
            .find(|(name, _, _)| name.eq_ignore_ascii_case(&value))
            .map(|(_, _, factor)| factor)
            .or_else(|| {
                parse_viewport_scale(&value, scene.default_scale_unit_factor())
            });
        let auto_scale = app.anno_scale.annotation_auto_scale;
        app.push_undo_snapshot(i, "VPSCALE");
        let applied = factor.is_some_and(|factor| {
            app.tabs[i]
                .scene
                .change_viewport_scale(target, auto_scale, |scene| {
                    scene.set_viewport_scale_factor_for(target, factor)
                })
        });
        if applied {
            app.tabs[i].dirty = true;
            let report = describe_viewport_scale(&app.tabs[i].scene, target);
            app.command_line.push_output(&report);
        } else {
            app.discard_last_undo_entry(i);
            app.command_line.push_error(
                crate::tf!("VPSCALE: cannot apply '{value}' (locked viewport or unknown scale).")
                    .as_ref(),
            );
        }
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "VPSCALE ",
    start: start_vpscale_args,
});

fn start_vplock_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let value = cmd
        .strip_prefix("VPLOCK")
        .map(|rest| rest.trim().to_ascii_uppercase())
        .unwrap_or_default();
    let scene = &app.tabs[i].scene;
    if scene.session.current_layout == "Model" {
        app.command_line
            .push_error(crate::t!("VPLOCK: switch to a paper layout first.").as_ref());
    } else {
        let target = scene
            .session.selection_set.selected
            .iter()
            .copied()
            .find(|handle| {
                // The sheet viewport is told by the layout's stored order, not
                // by its number: some drawings number it 2.
                matches!(
                    scene.session.document.get_entity(*handle),
                    Some(document::EntityType::Viewport(_))
                ) && !scene.is_sheet_viewport_handle(*handle)
            })
            .or_else(|| scene.layout_viewport_handles().into_iter().next());
        let Some(target) = target else {
            app.command_line
                .push_error(crate::t!("VPLOCK: no layout viewport to lock.").as_ref());
            return Some(Task::none());
        };
        let current = matches!(
            scene.session.document.get_entity(target),
            Some(document::EntityType::Viewport(vp)) if vp.status.locked
        );
        let next = match value.as_str() {
            "" | "TOGGLE" => Some(!current),
            "ON" | "YES" | "1" => Some(true),
            "OFF" | "NO" | "0" => Some(false),
            "?" => None,
            _ => {
                app.command_line.push_error(
                    crate::t!("VPLOCK: expected ON, OFF or TOGGLE.").as_ref(),
                );
                return Some(Task::none());
            }
        };
        if let Some(next) = next {
            app.push_undo_snapshot(i, "VPLOCK");
            if let Some(document::EntityType::Viewport(vp)) =
                app.tabs[i].scene.session.document.get_entity_mut(target)
            {
                vp.status.locked = next;
            }
            app.tabs[i].dirty = true;
            app.command_line.push_output(&crate::tf!(
                "VPLOCK: viewport display {}.",
                if next { "locked" } else { "unlocked" }
            ));
        } else {
            app.command_line.push_output(&crate::tf!(
                "VPLOCK: viewport is {}.",
                if current { "locked" } else { "unlocked" }
            ));
        }
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "VPLOCK ",
    start: start_vplock_args,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "DRAWORDER ",
    start: start_draworder_args,
});

/// VISUALSTYLES <name> — put the active viewport in one of the seven
/// render modes. The style-definition manager is not modelled.
fn start_visualstyles_args(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    use crate::modules::view::visual_style;
    let name = cmd.strip_prefix("VISUALSTYLES").unwrap_or("").trim();
    match visual_style::mode_for_keyword(name) {
        Some(mode) => return Some(Task::done(Message::RenderMenu(RenderMenuMsg::SetRenderMode(mode)))),
        // Listed from the table, so the names offered are the names
        // that work.
        None => app
            .command_line
            .push_info(crate::t!(visual_style::keyword_prompt()).as_ref()),
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "VISUALSTYLES ",
    start: start_visualstyles_args,
});

/// The command a dialog belongs to, for its help page.
fn dialog_help_topic(kind: ModalKind) -> Option<&'static str> {
    Some(match kind {
        ModalKind::Options => "OPTIONS",
        ModalKind::CuiLisp => "CUILOAD",
        ModalKind::Filter => "FILTER",
        ModalKind::QuickSelect => "QSELECT",
        ModalKind::LayerStateManager | ModalKind::LayerStateEditor => "LAYERSTATE",
        ModalKind::LayerTranslator => "LAYTRANS",
        ModalKind::DrawingUnits => "UNITS",
        ModalKind::PartsList => "PARTSLISTEDIT",
        ModalKind::PlanSheets => "PLANSHEETS",
        ModalKind::BlockDefinition => "BLOCK",
        ModalKind::PdfAttach => "PDFATTACH",
        ModalKind::PointCloudAttach => "POINTCLOUDATTACH",
        ModalKind::XrefAttach => "XATTACH",
        ModalKind::WriteBlock => "WBLOCK",
        ModalKind::GeometricTolerance => "TOLERANCE",
        ModalKind::AttDef => "ATTDEF",
        ModalKind::AttMan => "BATTMAN",
        ModalKind::Field => "FIELD",
        ModalKind::DraftingSettings => "DSETTINGS",
        ModalKind::Plot | ModalKind::PlotPreview => "PLOT",
        ModalKind::PrintAll => "PUBLISH",
        ModalKind::MultiPlot => "PUBLISH",
        ModalKind::LayoutManager => "PAGESETUP",
        ModalKind::TextStyle => "STYLE",
        ModalKind::TableStyle => "TABLESTYLE",
        ModalKind::MlStyle => "MLSTYLE",
        ModalKind::MLeaderStyle => "MLEADERSTYLE",
        ModalKind::DimStyle => "DIMSTYLE",
        ModalKind::LinetypeManager => "LINETYPE",
        ModalKind::Rename => "RENAME",
        ModalKind::Purge => "PURGE",
        ModalKind::DrawingProperties => "DWGPROPS",
        ModalKind::GeographicLocation => "GEOGRAPHICLOCATION",
        ModalKind::ReviewNote => "REVIEWNOTE",
        ModalKind::ViewTemplates => "VIEWTEMPLATE",
        ModalKind::SelectSimilarSettings => "SELECTSIMILAR",
        ModalKind::FindReplace => "FIND",
        ModalKind::Overkill => "OVERKILL",
        ModalKind::ArrayClassic => "ARRAYCLASSIC",
        ModalKind::ConformSurface => "CONFORMSURFACE",
        ModalKind::CompositeSurface => "CREATECOMPOSITESURFACE",
        ModalKind::SurfaceElevations => "SURFACEELEVATIONS",
        ModalKind::ShrinkWrap => "SHRINKWRAP",
        ModalKind::SurfaceOffset => "SURFACEOFFSET",
        ModalKind::ArchStyles => "STYLEMANAGER",
        ModalKind::CutFillMap => "CUTFILLMAP",
        ModalKind::ChangeElevation => "CHANGEELEVATION",
        ModalKind::CorridorProperties => "EDITCORRIDORPROPERTIES",
        ModalKind::CorridorSection => "VIEWEDITCORRIDORSECTION",
        ModalKind::SectionVolumes => "SECTIONVOLUMES",
        ModalKind::SectionSheets => "SECTIONSHEETS",
        ModalKind::ConformString => "CONFORMSTRING",
        ModalKind::ExtendGrade => "EXTENDGRADE",
        ModalKind::AlignmentReport => "ALIGNMENTREPORT",
        ModalKind::ConformDrainage => "CONFORMDRAINAGE",
        ModalKind::McExport => "MCEXPORT",
        ModalKind::ConformPoint => "CONFORMPOINT",
        ModalKind::PointStyle => "PTYPE",
        ModalKind::AttributeEditor => "EATTEDIT",
        ModalKind::VisualStyles => "VISUALSTYLES",
        ModalKind::ScaleManager => "SCALELISTEDIT",
        ModalKind::InsertTable => "TABLE",
        ModalKind::DataLinkManager => "DATALINK",
        ModalKind::DataExtraction => "DATAEXTRACTION",
        ModalKind::Spell => "SPELL",
        ModalKind::Txt2MtxtSettings => "TXT2MTXT",
        ModalKind::MatchPropSettings => "MATCHPROP",
        ModalKind::PluginManager => "PLUGINS",
        _ => return None,
    })
}

impl OpenCADStudio {
    /// What F1 / HELP without a name is about: the dialog that is up, else the
    /// running command, else the command or variable name typed on the
    /// command line, else the focused tool window. `None` opens the help
    /// home page.
    pub(in crate::app) fn help_context(&self) -> Option<String> {
        if let Some(state) = self.cui_editor.as_ref() {
            if self.tool_active(ModalKind::Cui) {
                return Some(crate::ui::window::cui_editor::help_of(state).to_string());
            }
        }
        if let Some(topic) = self.active_modal.and_then(dialog_help_topic) {
            return Some(topic.to_string());
        }
        if let Some(command) = self.tabs[self.active_tab].active_cmd.as_ref() {
            return Some(command.name().to_string());
        }
        if let Some(typed) = self.command_line.input.split_whitespace().next() {
            let typed = typed.to_ascii_uppercase();
            return Some(self.resolve_alias(&typed).unwrap_or(typed));
        }
        self.tool_ui
            .tool_focus
            .and_then(dialog_help_topic)
            .map(str::to_string)
    }

    /// Opens the help page of `topic` (the home page for `None`), at its
    /// heading when it has one (`Customize-Files#partial-files`).
    pub(in crate::app) fn open_help(&mut self, topic: Option<&str>) -> Task<Message> {
        let heading = topic.and_then(|topic| topic.split_once('#'));
        let url = match heading {
            Some((topic, heading)) => format!("{}#{heading}", help_url(Some(topic))),
            None => help_url(topic),
        };
        self.command_line
            .push_info(crate::tf!("Opening help: {}", url).as_ref());
        crate::sys::open_url(&url, self.windows.main_window)
    }
}

/// HELP opens the wiki; without a name (F1, which runs transparently) it
/// opens the page of what is in hand ([`OpenCADStudio::help_context`]), and
/// `HELP <name>` opens the page of a command or alias, or searches the wiki.
fn start_help_args(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let topic = match command_text.strip_prefix("HELP").map(str::trim) {
        Some(name) if !name.is_empty() => {
            let name = name.to_ascii_uppercase();
            Some(app.resolve_alias(&name).unwrap_or(name))
        }
        _ => app.help_context(),
    };
    Some(app.open_help(topic.as_deref()))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["HELP"],
    start_help_args
));

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "HELP ",
    start: start_help_args,
});

fn start_useri_args(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let is_real = cmd.starts_with("USERR");
    let rest = if is_real {
        cmd.trim_start_matches("USERR").trim()
    } else {
        cmd.trim_start_matches("USERI").trim()
    };
    let parts: Vec<&str> = rest.splitn(2, ' ').collect();
    let slot: Option<usize> = parts.first().and_then(|s| s.parse().ok());
    let value = parts.get(1).copied().unwrap_or("").trim();
    let i = app.active_tab;
    let h = &mut app.tabs[i].scene.session.document.header;
    match (slot, value, is_real) {
        (Some(n @ 1..=5), v, true) => {
            if let Ok(val) = v.parse::<f64>() {
                match n {
                    1 => h.user_real1 = val,
                    2 => h.user_real2 = val,
                    3 => h.user_real3 = val,
                    4 => h.user_real4 = val,
                    _ => h.user_real5 = val,
                }
                app.tabs[i].dirty = true;
                app.command_line
                    .push_output(crate::tf!("USERR{n} = {val}").as_ref());
            } else {
                app.command_line
                    .push_error(crate::t!("Usage: USERR <1-5> <real>").as_ref());
            }
        }
        (Some(n @ 1..=5), v, false) => {
            if let Ok(val) = v.parse::<i16>() {
                match n {
                    1 => h.user_int1 = val,
                    2 => h.user_int2 = val,
                    3 => h.user_int3 = val,
                    4 => h.user_int4 = val,
                    _ => h.user_int5 = val,
                }
                app.tabs[i].dirty = true;
                app.command_line
                    .push_output(crate::tf!("USERI{n} = {val}").as_ref());
            } else {
                app.command_line
                    .push_error(crate::t!("Usage: USERI <1-5> <integer>").as_ref());
            }
        }
        _ => app.command_line.push_error(
            crate::t!("Usage: USERI <1-5> <int> | USERR <1-5> <real>").as_ref(),
        ),
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "USERI ",
    start: start_useri_args,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "USERR ",
    start: start_useri_args,
});

/// ── Keyboard Shortcuts panel ──────────────────────────────────
fn start_shortcuts_args(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let raw_rest = cmd.trim_start_matches("SHORTCUTS").trim();
    let parts: Vec<&str> = raw_rest.splitn(3, ' ').collect();
    let sub = parts.first().map(|s| s.to_uppercase()).unwrap_or_default();
    match sub.as_str() {
        "" | "LIST" | "?" => {
            return Some(Task::done(Message::ShortcutsPanel(ShortcutsPanelMsg::Open)));
        }
        "SET" | "S" => {
            // SHORTCUTS SET <key> <command>
            // e.g. SHORTCUTS SET CTRL+D DIST
            let key = parts.get(1).map(|s| s.to_uppercase()).unwrap_or_default();
            let cmd_str = parts.get(2).map(|s| s.to_uppercase()).unwrap_or_default();
            if key.is_empty() || cmd_str.is_empty() {
                app.command_line.push_error(crate::t!("Usage: SHORTCUTS SET <key> <command>  e.g. SHORTCUTS SET CTRL+D DIST").as_ref());
            } else {
                let key = crate::app::shortcuts::normalize_key(&key);
                if key.is_empty() {
                    app.command_line.push_error(crate::t!("Usage: SHORTCUTS SET <key> <command>  e.g. SHORTCUTS SET CTRL+D DIST").as_ref());
                } else {
                    if crate::ui::cui::mouse::button_of_key(&key).is_some() {
                        app.set_mouse_keys(&[(key.clone(), cmd_str.clone())]);
                    } else {
                        app.shortcut_editor
                            .shortcut_bindings
                            .insert(key.clone(), cmd_str.clone());
                    }
                    crate::app::shortcuts::sync_space_dispatch_flag(
                        &app.shortcut_editor.shortcut_bindings,
                    );
                    app.persist_settings_if_changed();
                    app.command_line.push_output(
                        crate::tf!("Shortcut set: {key} → {cmd_str}").as_ref(),
                    );
                }
            }
        }
        "CLEAR" | "DELETE" | "REMOVE" => {
            let key = parts.get(1).map(|s| s.to_uppercase()).unwrap_or_default();
            if key.is_empty() {
                app.command_line
                    .push_error(crate::t!("Usage: SHORTCUTS CLEAR <key>").as_ref());
            } else if let Some((group, button)) = crate::ui::cui::mouse::button_of_key(&key) {
                let slot = app.cui.resolved().mouse_button(group, button);
                if slot.is_some_and(|slot| !slot.command.is_empty()) {
                    app.set_mouse_keys(&[(key.clone(), String::new())]);
                    app.command_line
                        .push_output(crate::tf!("Shortcut '{key}' removed.").as_ref());
                } else {
                    app.command_line
                        .push_error(crate::tf!("Shortcut '{key}' not found.").as_ref());
                }
            } else if app
                .shortcut_editor.shortcut_bindings
                .remove(&crate::app::shortcuts::normalize_key(&key))
                .is_some()
            {
                crate::app::shortcuts::sync_space_dispatch_flag(
                    &app.shortcut_editor.shortcut_bindings,
                );
                app.persist_settings_if_changed();
                app.command_line
                    .push_output(crate::tf!("Shortcut '{key}' removed.").as_ref());
            } else {
                app.command_line
                    .push_error(crate::tf!("Shortcut '{key}' not found.").as_ref());
            }
        }
        _ => {
            app.command_line.push_error(
                crate::t!("Usage: SHORTCUTS LIST | SET <key> <cmd> | CLEAR <key>")
                    .as_ref(),
            );
        }
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["SHORTCUTS"],
    start_shortcuts_args
));

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "SHORTCUTS ",
    start: start_shortcuts_args,
});

fn start_alignspace_model_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let points: Vec<glam::DVec2> = cmd["ALIGNSPACE_MODEL ".len()..]
        .split_whitespace()
        .filter_map(|v| v.parse::<f64>().ok())
        .collect::<Vec<_>>()
        .as_chunks::<3>()
        .0
        .iter()
        .map(|p| glam::DVec2::new(p[0], p[1]))
        .collect();
    let Some((viewport, model)) = app.pending.alignspace_pending.take() else {
        return Some(Task::none());
    };
    if cmd.starts_with("ALIGNSPACE_MODEL ") {
        use crate::modules::layout::alignspace::AlignSpacePointsCommand;
        let command = AlignSpacePointsCommand::paper(points.len());
        app.command_line.push_info(&command.prompt());
        app.tabs[i].active_cmd = Some(Box::new(command));
        app.pending.alignspace_pending = Some((viewport, points));
        app.viewport_switch_keeps_command = true;
        return Some(Task::done(Message::Space(SpaceMsg::ExitViewport)));
    }
    if app.tabs[i]
        .scene
        .align_viewport_view(viewport, &model, &points)
    {
        app.push_undo_snapshot(i, "ALIGNSPACE");
        app.tabs[i].dirty = true;
        let report = describe_viewport_scale(&app.tabs[i].scene, viewport);
        app.command_line.push_output(&report);
    } else {
        app.command_line.push_error(
            crate::t!("ALIGNSPACE: the points must not coincide.").as_ref(),
        );
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "ALIGNSPACE_MODEL ",
    start: start_alignspace_model_args,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "ALIGNSPACE_PAPER ",
    start: start_alignspace_model_args,
});

fn start_chspace_target_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let Some(handles) = app.pending.chspace_pending.take() else {
        return Some(Task::none());
    };
    let scene = &app.tabs[i].scene;
    let Some(frame) = scene
        .session.active_viewport
        .and_then(|vp| scene.viewport_frame(vp))
        .filter(crate::scene::viewport_ref::ViewportFrame::is_plan)
    else {
        app.command_line.push_error(
            crate::t!("CHSPACE: No plan-view viewport to change space through.")
                .as_ref(),
        );
        return Some(Task::none());
    };
    app.chspace_through(i, handles, false, frame);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["CHSPACE_TARGET"],
    start_chspace_target_args
));

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "CHSPACE_TARGET ",
    start: start_chspace_target_args,
});

/// Edit a USERI1..USERI5 / USERR1..USERR5 slot. Lets the user
/// store drawing-scoped scalars (and save them through round-trip)
/// even though we don't have a LISP / DIESEL runtime yet.
/// USERI 1 42        → header.user_int1 = 42
/// USERR 3 1.5e-3    → header.user_real3 = 0.0015
fn start_useri(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    use crate::command::UserRegCommand;
    let name = if cmd == "USERR" { "USERR" } else { "USERI" };
    let c = UserRegCommand::new(name);
    app.command_line.push_info(&c.prompt());
    app.tabs[i].active_cmd = Some(Box::new(c));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["USERI", "USERR"],
    start_useri
));

fn start_parameters(app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    // Inside a block edit session the command names the definition's
    // parameters, which the docked manager lists and edits; the global
    // formula modal is what is left when no definition is open.
    if app.tabs[app.active_tab]
        .active_block_edit_session()
        .is_some()
    {
        let id = crate::ui::dock::PanelId::ParametersManager;
        let open = !app.dock_panel_visible(id);
        return Some(app.dock_set_open(id, open));
    }
    Some(Task::done(Message::NamedParameters(NamedParametersMsg::Open)))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["PARAMETERS"],
    start_parameters
));

/// ── VPSCALE / VPLOCK — per-viewport plot scale and lock ──────
/// A layout viewport is the only place a repeatable plot scale can
/// live, so both commands refuse to run in model space.
fn start_vpscale(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    if app.tabs[i].scene.session.current_layout == "Model" {
        app.command_line
            .push_error(crate::t!("VPSCALE: switch to a paper layout first.").as_ref());
    } else {
        use crate::command::ValuePromptCommand;
        let c = ValuePromptCommand::new(
            "VPSCALE",
            "VPSCALE  Enter scale (1:50, 0.02 or ? to list) <current>:",
        );
        app.command_line.push_info(&c.prompt());
        app.tabs[i].active_cmd = Some(Box::new(c));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["VPSCALE", "-VPSCALE"],
    start_vpscale
));

fn start_vplock(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    if app.tabs[i].scene.session.current_layout == "Model" {
        app.command_line
            .push_error(crate::t!("VPLOCK: switch to a paper layout first.").as_ref());
    } else {
        use crate::command::ValuePromptCommand;
        let c =
            ValuePromptCommand::new("VPLOCK", "VPLOCK  Enter ON/OFF/TOGGLE <toggle>:");
        app.command_line.push_info(&c.prompt());
        app.tabs[i].active_cmd = Some(Box::new(c));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["VPLOCK", "-VPLOCK"],
    start_vplock
));

/// ── CHSPACE — move objects between model and paper space through
/// a viewport, keeping their apparent size and place (#1428).
/// Inside a viewport the selection goes to the sheet; on the
/// sheet it goes into the model through the viewport under it.
fn start_chspace(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let handles: Vec<document::Handle> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(h, _)| h)
        .collect();
    if app.tabs[i].scene.session.current_layout == "Model" {
        app.command_line.push_error(
            crate::t!("CHSPACE: Command not allowed in the Model tab.").as_ref(),
        );
        return Some(Task::none());
    }
    if handles.is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let cmd = SelectObjectsCommand::new("CHSPACE");
        app.command_line.push_info(&cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(cmd));
        return Some(Task::none());
    }
    // From the sheet with several viewports, ask which one the
    // objects go into; Ctrl+R or a double-click makes it current.
    if app.tabs[i].scene.session.active_viewport.is_none()
        && app.tabs[i].scene.viewport_list().len() > 1
    {
        use crate::command::ValuePromptCommand;
        app.pending.chspace_pending = Some(handles);
        let c = ValuePromptCommand::new(
            "CHSPACE_TARGET",
            "CHSPACE  Set the TARGET viewport active and press ENTER to continue:",
        );
        app.command_line.push_info(&c.prompt());
        app.tabs[i].active_cmd = Some(Box::new(c));
        return Some(Task::none());
    }
    let scene = &app.tabs[i].scene;
    let to_paper = scene.session.active_viewport.is_some();
    let frame = match scene.session.active_viewport {
        Some(vp) => scene.viewport_frame(vp),
        None => {
            // The viewport under the middle of the selection.
            let (mut lo, mut hi) = (glam::DVec2::MAX, glam::DVec2::MIN);
            for wire in scene.wire_models_for(&handles) {
                let [x0, y0, x1, y1] = wire.aabb.map(f64::from);
                if [x0, y0, x1, y1].iter().all(|v| v.is_finite()) {
                    lo = lo.min(glam::DVec2::new(x0, y0));
                    hi = hi.max(glam::DVec2::new(x1, y1));
                }
            }
            let mid = (lo + hi) * 0.5;
            mid.is_finite()
                .then(|| scene.viewport_frames_at_paper_point(mid.extend(0.0)))
                .and_then(|frames| frames.into_iter().next())
        }
    };
    let Some(frame) = frame.filter(crate::scene::viewport_ref::ViewportFrame::is_plan) else {
        app.command_line.push_error(
            crate::t!("CHSPACE: No plan-view viewport to change space through.")
                .as_ref(),
        );
        return Some(Task::none());
    };
    app.chspace_through(i, handles, to_paper, frame);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["CHSPACE"],
    start_chspace
));

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["HATCHTOBACK"],
    start_hatchtoback
));

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["DRAWORDER"],
    start_draworder
));

/// HIDE — hidden-line view of the active viewport.
fn start_hide(_app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    Some(Task::done(Message::RenderMenu(RenderMenuMsg::SetRenderMode(
        document::entities::ViewportRenderMode::HiddenLine,
    ))))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["HIDE"],
    start_hide
));

/// SYNCPVIEWPORTS — copy the first selected viewport's display settings
/// (view direction/target, scale, snap/grid, frozen layers) to the rest.
fn start_syncpviewports(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let vps: Vec<document::Handle> = app.tabs[i]
        .scene
        .selected_entities()
        .iter()
        .filter(|(_, e)| matches!(e, document::EntityType::Viewport(_)))
        .map(|(h, _)| *h)
        .filter(|handle| !app.tabs[i].scene.is_layer_locked(*handle))
        .collect();
    // The layout's own sheet viewport is neither a master nor a viewport to
    // sync: its view is the sheet's own.
    let vps = app.tabs[i].scene.without_sheet_viewports(&vps);
    if vps.len() < 2 {
        app.command_line.push_error(
            crate::t!("SYNCPVIEWPORTS: select two or more viewports (the first is the master).").as_ref(),
        );
        return Some(Task::none());
    }
    let src = match app.tabs[i].scene.session.document.get_entity(vps[0]) {
        Some(document::EntityType::Viewport(vp)) => vp.clone(),
        _ => {
            app.command_line.push_error(
                crate::t!("SYNCPVIEWPORTS: master is not a viewport.").as_ref(),
            );
            return Some(Task::none());
        }
    };
    app.push_undo_snapshot(i, "SYNCPVIEWPORTS");
    let mut n = 0usize;
    for h in &vps[1..] {
        if let Some(document::EntityType::Viewport(vp)) =
            app.tabs[i].scene.session.document.get_entity_mut(*h)
        {
            vp.view_direction = src.view_direction;
            vp.view_target = src.view_target;
            vp.view_height = src.view_height;
            vp.snap_base = src.snap_base;
            vp.snap_spacing = src.snap_spacing;
            vp.snap_angle = src.snap_angle;
            vp.grid_spacing = src.grid_spacing;
            vp.grid_major = src.grid_major;
            vp.frozen_layers = src.frozen_layers.clone();
            n += 1;
        }
    }
    app.tabs[i].dirty = true;
    app.command_line.push_output(
        crate::tf!("SYNCPVIEWPORTS: synced {n} viewport(s) to the master.").as_ref(),
    );
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["SYNCPVIEWPORTS", "VPSYNC"],
    start_syncpviewports
));

/// ── Viewport arrangement shortcuts ────────────────────────────
/// Tile the model viewports into preset splits. Each delegates to the
/// matching VPORTS configuration so the Model/paper handling stays in
/// one place.
fn start_horizontal(app: &mut OpenCADStudio, _command_text: &str, i: usize) -> Option<Task<Message>> {
    app.dispatch_families("VPORTS 2H", i)
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["HORIZONTAL"],
    start_horizontal
));

fn start_vertical(app: &mut OpenCADStudio, _command_text: &str, i: usize) -> Option<Task<Message>> {
    app.dispatch_families("VPORTS 2V", i)
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["VERTICAL"],
    start_vertical
));

fn start_vpjoin(app: &mut OpenCADStudio, _command_text: &str, i: usize) -> Option<Task<Message>> {
    app.dispatch_families("VPORTS SINGLE", i)
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["VPJOIN"],
    start_vpjoin
));

fn start_cascade(app: &mut OpenCADStudio, _command_text: &str, i: usize) -> Option<Task<Message>> {
    app.dispatch_families("VPORTS 4", i)
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["CASCADE"],
    start_cascade
));

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["VPORTS", "-VPORTS"],
    start_vports_args
));

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "VPORTS ",
    start: start_vports_args,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "-VPORTS ",
    start: start_vports_args,
});

/// ── Color Scheme / Theme selector ─────────────────────────────
fn start_colorscheme_prompt(app: &mut OpenCADStudio, _command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::command::ValuePromptCommand;
    let c = ValuePromptCommand::new(
        "COLORSCHEME",
        "COLORSCHEME  Enter theme name (or ? to list):",
    );
    app.command_line.push_output(&crate::tf!(
        "Available themes: {}",
        "DARK LIGHT DRACULA NORD SOLARIZED_LIGHT SOLARIZED_DARK \
         GRUVBOX_LIGHT GRUVBOX_DARK TOKYONIGHT TOKYONIGHTSTORM TOKYONIGHTLIGHT \
         KANAGAWAWAVE KANAGAWADRAGON KANAGAWALOTUS MOONFLY NIGHTFLY OXOCARBON FERRA \
         SYSTEM (follows the OS or browser color scheme)",
    ));
    app.command_line.push_info(&crate::tf!(
        "Current color scheme: <{}>",
        app.theme.ui_theme.name
    ));
    app.command_line.push_info(&c.prompt());
    app.tabs[i].active_cmd = Some(Box::new(c));
    Some(Task::none())
}

inventory::submit!(crate::app::commands::AppCommandMatch {
    matches: |cmd| cmd.eq_ignore_ascii_case("COLORSCHEME"),
    start: start_colorscheme_prompt,
});

fn start_colorscheme_args(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let sub = cmd.split_once(' ').map(|(_, r)| r.trim()).unwrap_or("");
    let upper_sub = sub.to_ascii_uppercase();
    if upper_sub.is_empty() {
        app.command_line.push_output(&crate::tf!(
            "Current color scheme: <{}>",
            app.theme.ui_theme.name
        ));
        return Some(Task::none());
    }
    if upper_sub == "LIST" || upper_sub == "?" {
        app.command_line.push_output(&crate::tf!("Available themes: {}",
            "DARK LIGHT DRACULA NORD SOLARIZED_LIGHT SOLARIZED_DARK \
             GRUVBOX_LIGHT GRUVBOX_DARK TOKYONIGHT TOKYONIGHTSTORM TOKYONIGHTLIGHT \
             KANAGAWAWAVE KANAGAWADRAGON KANAGAWALOTUS MOONFLY NIGHTFLY OXOCARBON FERRA \
             FUSION_BLACK FUSION_WHITE STUDIO_DARK \
             SYSTEM (follows the OS or browser color scheme)",
        ));
        return Some(Task::none());
    }
    if sub == "0" || sub == "1" {
        app.command_line.push_error(
            crate::t!("COLORSCHEME: 0 and 1 are COLORTHEME options. Enter a theme name (e.g. DARK, LIGHT, DRACULA) or use COLORTHEME.").as_ref(),
        );
        return Some(Task::none());
    }
    // SYSTEM keeps its own name in the saved config and resolves
    // to a concrete Light/Dark theme at run time — the browser's
    // prefers-color-scheme on the web, the Windows personalization
    // setting natively. Re-running the command re-resolves; there
    // is no live preference listener.
    if upper_sub == "SYSTEM" {
        if app.theme.ui_theme.name == "Custom" {
            app.theme.saved_custom_palette = Some(app.theme.ui_theme.palette);
        }
        let resolved = crate::app::config::resolve_system_theme();
        let name = resolved.to_string();
        app.theme.ui_theme.name = "System".to_string();
        app.theme.ui_theme.palette =
            crate::app::config::UiThemePalette::from_iced(resolved.seed());
        app.theme.theme_color_inputs = app.theme.ui_theme.palette.hex_values();
        app.theme.active_theme = resolved;
        app.sync_model_space_theme(true);
        app.persist_settings_if_changed();
        app.command_line.push_output(
            crate::tf!("Color scheme set to 'System' (currently {name}).").as_ref(),
        );
        return Some(Task::none());
    }
    let theme = crate::app::config::parse_theme_name(sub);
    if let Some(t) = theme {
        if app.theme.ui_theme.name == "Custom" {
            app.theme.saved_custom_palette = Some(app.theme.ui_theme.palette);
        }
        let name = t.to_string();
        app.theme.ui_theme.name = t.to_string();
        app.theme.ui_theme.palette = crate::app::config::UiThemePalette::from_iced(t.seed());
        app.theme.theme_color_inputs = app.theme.ui_theme.palette.hex_values();
        app.theme.active_theme = t.clone();
        app.sync_model_space_theme(true);
        app.persist_settings_if_changed();
        app.command_line
            .push_output(crate::tf!("Color scheme set to '{name}'.").as_ref());
        Some(Task::none())
    } else {
        app.command_line.push_error(
            crate::tf!(
                "COLORSCHEME: unknown theme '{}'. Type COLORSCHEME LIST for options.",
                sub
            )
            .as_ref(),
        );
        Some(Task::none())
    }
}

inventory::submit!(crate::app::commands::AppCommandMatch {
    matches: |cmd| cmd.to_ascii_uppercase().starts_with("COLORSCHEME "),
    start: start_colorscheme_args,
});

impl OpenCADStudio {
    /// CHSPACE's move: `handles` to the other space through `frame`, keeping
    /// their apparent size and place.
    fn chspace_through(
        &mut self,
        i: usize,
        handles: Vec<document::Handle>,
        to_paper: bool,
        frame: crate::scene::viewport_ref::ViewportFrame,
    ) {
        use crate::command::EntityTransform as T;
        let z = glam::DVec3::Z;
        let steps = if to_paper {
            [
                T::Translate((-frame.model_target).extend(0.0)),
                T::Rotate {
                    center: glam::DVec3::ZERO,
                    axis: z,
                    angle_rad: frame.twist,
                },
                T::Scale {
                    center: glam::DVec3::ZERO,
                    factor: frame.scale,
                },
                T::Translate(frame.paper_center.extend(0.0)),
            ]
        } else {
            [
                T::Translate((-frame.paper_center).extend(0.0)),
                T::Scale {
                    center: glam::DVec3::ZERO,
                    factor: 1.0 / frame.scale,
                },
                T::Rotate {
                    center: glam::DVec3::ZERO,
                    axis: z,
                    angle_rad: -frame.twist,
                },
                T::Translate(frame.model_target.extend(0.0)),
            ]
        };
        self.push_undo_snapshot(i, "CHSPACE");
        let scene = &mut self.tabs[i].scene;
        let entities: Vec<document::EntityType> = handles
            .iter()
            .filter_map(|h| scene.session.document.get_entity(*h).cloned())
            .collect();
        scene.session.deselect_all();
        scene.erase_entities(&handles);
        // The clones land in the other space: the sheet with no active
        // viewport, the model with one.
        let active = scene.session.active_viewport;
        scene.session.active_viewport = if to_paper { None } else { Some(frame.viewport) };
        let moved: Vec<document::Handle> = entities
            .into_iter()
            .map(|e| scene.add_entity_clone(e))
            .collect();
        scene.session.active_viewport = active;
        for step in &steps {
            scene.transform_entities(&moved, step);
        }
        self.tabs[i].dirty = true;
        let count = moved.len();
        self.command_line.push_output(
            if to_paper {
                crate::tf!("CHSPACE: {count} object(s) changed to paper space.")
            } else {
                crate::tf!("CHSPACE: {count} object(s) changed to model space.")
            }
            .as_ref(),
        );
    }
}

#[cfg(test)]
mod vports_dropdown_tests {
    use crate::app::{Message, OpenCADStudio};
    use crate::ui::cui::ribbon::{items_deep, PanelItem};

    #[test]
    fn each_viewport_configuration_in_the_dropdown_tiles_the_model_view() {
        let panels = &crate::ui::cui::main_cui().ribbon_panels;
        let items = panels.iter().flat_map(|panel| items_deep(&panel.rows));
        let split = items
            .filter_map(|item| match item {
                PanelItem::Split(split) if split.id == "VPORTS_CONFIG" => Some(split),
                _ => None,
            })
            .next()
            .expect("a dropdown");
        assert_eq!(split.tools.len(), 10);
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        for tool in &split.tools {
            let cmd = crate::ui::cui::xml::button_line(&tool.command);
            let want = match cmd.trim_start_matches("VPORTS ").as_bytes()[0] {
                b'S' => 1,
                digit => usize::from(digit - b'0'),
            };
            let _ = app.update(Message::DropdownSelectItem {
                dropdown_id: "VPORTS_CONFIG",
                cmd,
            });
            assert_eq!(
                app.tabs[i].scene.view_state.model_tiles.borrow().len(),
                want,
                "{cmd}"
            );
        }
    }
}

#[cfg(test)]
mod viewport_highlight_tests {
    use crate::ui::messages::ViewportMsg;
    use crate::ui::ribbon::RibbonMsg;
    use crate::app::{Message, OpenCADStudio};

    /// On the chip's outline switch the active viewport keeps its outline
    /// (the pointer is off the drawing there), and a wheel step changes it
    /// at once.
    #[test]
    fn the_outline_switch_keeps_the_active_viewport_outlined_while_its_wheel_turns() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        app.tabs[i].scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
        let _ = app.update(Message::DropdownSelectItem {
            dropdown_id: "VPORTS_CONFIG",
            cmd: "VPORTS 2V",
        });
        assert_eq!(app.tabs[i].scene.view_state.model_tiles.borrow().len(), 2);
        app.tabs[i].scene.selection.borrow_mut().input.pointer_away = true;
        assert!(
            app.model_viewport_outline(&app.tabs[i]).is_none(),
            "pointer away: no outline"
        );

        app.tabs[i].scene.sync_tiles_from_panes(800.0, 600.0);
        app.tabs[i].scene.view_state.active_model_tile.set(1);

        let _ = app.update(Message::Viewport(ViewportMsg::OutlineSwitchHover(true)));
        let (rect, alpha) = app
            .model_viewport_outline(&app.tabs[i])
            .expect("outline on the switch");
        assert!(
            rect.x > 350.0 && rect.width < 450.0 && rect.height > 550.0,
            "the right-hand viewport: {rect:?}"
        );
        assert!((alpha - 0.5).abs() < 1e-6);
        let _ = app.update(Message::Viewport(ViewportMsg::HighlightOpacity(70)));
        let (_, alpha) = app.model_viewport_outline(&app.tabs[i]).unwrap();
        assert!((alpha - 0.7).abs() < 1e-6, "the wheel step shows at once");

        let _ = app.update(Message::Viewport(ViewportMsg::OutlineSwitchHover(false)));
        assert!(
            app.model_viewport_outline(&app.tabs[i]).is_none(),
            "gone once the pointer leaves"
        );
    }

    /// The switch can disappear under a resting pointer and a removed widget
    /// sends no exit; the outline must not stay pinned afterwards.
    #[test]
    fn the_outline_switch_hover_ends_when_the_chip_goes_away() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        app.tabs[i].scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
        let two = |app: &mut OpenCADStudio| {
            let _ = app.update(Message::DropdownSelectItem {
                dropdown_id: "VPORTS_CONFIG",
                cmd: "VPORTS 2V",
            });
            app.tabs[app.active_tab]
                .scene
                .selection
                .borrow_mut()
                .input
                .pointer_away = true;
            let _ = app.update(Message::Viewport(ViewportMsg::OutlineSwitchHover(true)));
            assert!(app
                .model_viewport_outline(&app.tabs[app.active_tab])
                .is_some());
        };

        two(&mut app);
        let _ = app.update(Message::DropdownSelectItem {
            dropdown_id: "VPORTS_CONFIG",
            cmd: "VPORTS SINGLE",
        });
        let _ = app.update(Message::DropdownSelectItem {
            dropdown_id: "VPORTS_CONFIG",
            cmd: "VPORTS 2V",
        });
        app.tabs[i].scene.selection.borrow_mut().input.pointer_away = true;
        assert!(
            app.model_viewport_outline(&app.tabs[i]).is_none(),
            "a viewport count change ends the hover"
        );

        two(&mut app);
        let _ = app.update(Message::Window(crate::ui::messages::WindowMsg::Resized(700.0, 500.0)));
        assert!(
            app.model_viewport_outline(&app.tabs[i]).is_none(),
            "a resize ends the hover"
        );

        two(&mut app);
        let _ = app.update(Message::Viewport(ViewportMsg::HighlightOpacity(60)));
        assert!(
            app.model_viewport_outline(&app.tabs[i]).is_some(),
            "a wheel step keeps it"
        );
    }

    #[test]
    fn the_ribbon_switch_and_the_variables_control_the_hover_outline() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        assert!(app.theme.model_space.viewport_hover_highlight, "on by default");
        assert_eq!(
            app.theme.model_space.viewport_hover_opacity, 50,
            "soft by default"
        );
        let click = || {
            Message::Ribbon(RibbonMsg::ToolClick {
                tool_id: "VPHIGHLIGHT".to_string(),
                event: crate::modules::ModuleEvent::Command("VPHIGHLIGHT TOGGLE".to_string()),
            })
        };
        let _ = app.update(click());
        assert!(
            !app.theme.model_space.viewport_hover_highlight,
            "the switch turns it off"
        );
        assert!(
            !app.ribbon.show_viewport_highlight,
            "and its light goes out"
        );
        let _ = app.update(click());
        assert!(app.theme.model_space.viewport_hover_highlight, "and on again");
        assert!(app.ribbon.show_viewport_highlight);

        let _ = app.run_command_line("VPHIGHLIGHT 0");
        assert!(!app.theme.model_space.viewport_hover_highlight);
        let _ = app.run_command_line("VPHIGHLIGHTOPACITY 40");
        assert_eq!(app.theme.model_space.viewport_hover_opacity, 40);
        let _ = app.run_command_line("VPHIGHLIGHTOPACITY 140");
        assert_eq!(
            app.theme.model_space.viewport_hover_opacity, 40,
            "out of range is refused"
        );
    }

    #[test]
    fn the_hovered_viewport_is_the_one_under_the_cursor() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let at = |app: &OpenCADStudio, x: f32| {
            app.tabs[i]
                .scene
                .hovered_model_pane_px(800.0, 600.0, Some(iced::Point::new(x, 300.0)))
        };
        assert_eq!(at(&app, 100.0), None, "one viewport: nothing to tell apart");
        let _ = app.run_command_line("VPORTS 2V");
        let left = at(&app, 100.0).expect("left viewport");
        let right = at(&app, 700.0).expect("right viewport");
        assert!(left.x < 1.0 && left.x + left.width < 401.0, "{left:?}");
        assert!(
            right.x > 399.0 && right.x + right.width > 799.0,
            "{right:?}"
        );
        assert_eq!(
            at(&app, 400.0),
            None,
            "on the divider no viewport is outlined"
        );
    }
}

#[cfg(test)]
mod typed_unit_tests {
    use super::*;

    /// A viewport scale typed as a plain factor takes arithmetic.
    #[test]
    fn a_viewport_scale_factor_takes_arithmetic() {
        let scale = parse_viewport_scale("=1/50", 1.0).expect("a factor");
        assert!((scale - 0.02).abs() < 1e-12);
        assert_eq!(
            parse_viewport_scale("2m", 1.0),
            None,
            "a length is no scale"
        );
    }
}

#[cfg(test)]
#[path = "vpscale_annotation_tests.rs"]
mod vpscale_annotation_tests;
