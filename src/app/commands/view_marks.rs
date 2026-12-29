//! VIEWTITLE and SCALEBAR: place the title or the scale bar of a layout
//! viewport. What keeps them in step with it is in `scene::view_marks`.

use document::entities::{AttributeEntity, Insert};
use document::types::Vector3;
use document::{EntityType, Handle};
use iced::Task;

use crate::app::{Message, OpenCADStudio, VARIES_LABEL};
use crate::entities::view_mark::{self, Kind, Mark, Units};
use crate::modules::annotate::view_mark_cmd::{ViewMarkCommand, BAR, TITLE};
use crate::scene::model::object::{PropSection, PropValue, Property};
use crate::scene::{ChangeKind, Scene};

/// The Properties row with the name of the viewports.
pub(in crate::app) const VIEWPORT_NAME_FIELD: &str = "vp_name";

/// The clear height the title needs under the viewport, in millimetres, and
/// that of a bar which goes under the title.
const BELOW_MM: f64 = 9.0;
const UNDER_TITLE_MM: f64 = 20.0;

fn command_name(text: &str) -> Option<&'static str> {
    [TITLE, BAR]
        .into_iter()
        .find(|name| text.trim().eq_ignore_ascii_case(name))
}

/// The viewport that `handle` is, or that the title or bar `handle` follows,
/// when it is on the current layout.
fn meant_viewport(scene: &Scene, handle: Handle) -> Option<Handle> {
    let viewport = match scene.session.document.get_entity(handle)? {
        EntityType::Viewport(_) => handle,
        EntityType::Insert(insert) => Mark::of(insert)?.viewport,
        _ => return None,
    };
    scene
        .layout_viewport_handles()
        .contains(&viewport)
        .then_some(viewport)
}

/// The first "View n" that no viewport of the drawing has.
fn free_name(scene: &Scene) -> String {
    let document = &scene.session.document;
    let used: Vec<String> = document
        .entities()
        .filter(|entity| matches!(entity, EntityType::Viewport(_)))
        .map(|entity| view_mark::viewport_name(document, entity.common().handle))
        .collect();
    let mut n = 1;
    loop {
        let name = crate::tf!("View {n}").into_owned();
        if !used.iter().any(|one| one.eq_ignore_ascii_case(&name)) {
            return name;
        }
        n += 1;
    }
}

/// The paper units in a millimetre of the current layout.
pub(in crate::app) fn paper_unit(scene: &Scene) -> f64 {
    let current = &scene.session.current_layout;
    scene
        .session
        .find_layout(|name| name == current)
        .map_or(1.0, |(_, layout)| Scene::layout_unit_factor(layout))
}

/// Whether a sheet set placed the view that `viewport` shows: its named view
/// on the sheet has the frame of the viewport.
fn is_sheet_set_view(scene: &Scene, viewport: Handle) -> bool {
    let document = &scene.session.document;
    let Some(EntityType::Viewport(vp)) = document.get_entity(viewport) else {
        return false;
    };
    let near = |a: f64, b: f64| (a - b).abs() <= 1e-6 * vp.width.max(vp.height).max(1.0);
    document.views.iter().any(|view| {
        view.paper_space
            && near(view.center.x, vp.center.x)
            && near(view.center.y, vp.center.y)
            && near(view.width, vp.width)
            && near(view.height, vp.height)
    })
}

/// Asks for what `command` still has to know of `viewport`.
fn ask(
    app: &mut OpenCADStudio,
    i: usize,
    command: &'static str,
    viewport: Handle,
) -> Task<Message> {
    let scene = &app.tabs[i].scene;
    if command == BAR {
        if scene.viewport_true_scale(viewport).is_none() {
            app.command_line.push_error(
                crate::t!("SCALEBAR: a perspective or tilted view has no single scale, so no scale bar is correct for it.")
                    .as_ref(),
            );
            return Task::none();
        }
        let units = if scene.session.prefers_imperial_scales() == Some(true) {
            Units::Imperial
        } else {
            Units::Metric
        };
        if scene.session.document.header.insertion_units == 0 {
            app.command_line.push_info(
                crate::t!("SCALEBAR: the drawing has no unit (INSUNITS). One drawing unit is read as a millimetre, or as an inch in an imperial drawing.")
                    .as_ref(),
            );
        }
        return app.start_count_command(i, Box::new(ViewMarkCommand::place(BAR, viewport, units)));
    }
    if is_sheet_set_view(scene, viewport) {
        app.command_line.push_info(
            crate::t!("VIEWTITLE: a sheet set placed this view and can give it a label block. The name entered here does not change the sheet set.")
                .as_ref(),
        );
    }
    let next = if view_mark::viewport_name(&app.tabs[i].scene.session.document, viewport).is_empty()
    {
        ViewMarkCommand::name(viewport, free_name(&app.tabs[i].scene))
    } else {
        ViewMarkCommand::place(TITLE, viewport, Units::Metric)
    };
    app.start_count_command(i, Box::new(next))
}

fn start(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let name = command_name(command_text)?;
    let session = &app.tabs[i].scene.session;
    if session.current_layout == "Model" || session.active_viewport.is_some() {
        let message = crate::tf!("{name}: switch to the paper space of a layout first.");
        app.command_line.push_error(&message);
        return Some(Task::none());
    }
    let scene = &app.tabs[i].scene;
    let viewports = scene.layout_viewport_handles();
    let selected = scene
        .selected_handles_in_order()
        .into_iter()
        .find_map(|handle| meant_viewport(scene, handle));
    let viewport = match (selected, viewports.as_slice()) {
        (Some(chosen), _) => Some(chosen),
        (None, [only]) => Some(*only),
        (None, []) => {
            let message = crate::tf!("{name}: the layout has no viewport.");
            app.command_line.push_error(&message);
            return Some(Task::none());
        }
        _ => None,
    };
    app.tabs[i].scene.session.deselect_all();
    Some(match viewport {
        Some(viewport) => ask(app, i, name, viewport),
        None => app.start_count_command(i, Box::new(ViewMarkCommand::pick(name))),
    })
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &[TITLE, BAR],
    start
));

fn handle(text: &str) -> Option<Handle> {
    u64::from_str_radix(text, 16).ok().map(Handle::new)
}

fn start_for(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let mut words = command_text.split_whitespace().skip(1);
    let name = command_name(words.next()?)?;
    let picked = handle(words.next()?)?;
    Some(match meant_viewport(&app.tabs[i].scene, picked) {
        Some(viewport) => ask(app, i, name, viewport),
        None => {
            app.command_line
                .push_error(crate::t!("Object selected was not a viewport.").as_ref());
            app.start_count_command(i, Box::new(ViewMarkCommand::pick(name)))
        }
    })
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "_VIEWMARKFOR ",
    start: start_for
});

fn start_place(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let mut words = command_text.splitn(6, ' ').skip(1);
    let command = command_name(words.next()?)?;
    let viewport = handle(words.next()?)?;
    let units = Units::from_key(words.next()?)?;
    let point: Vec<f64> = words
        .next()?
        .split(',')
        .filter_map(|v| v.parse().ok())
        .collect();
    let point = match point.as_slice() {
        [x, y] => Some((*x, *y)),
        _ => None,
    };
    let name = words.next().unwrap_or_default();
    // A script can name any object.
    if meant_viewport(&app.tabs[i].scene, viewport) != Some(viewport) {
        app.command_line
            .push_error(crate::t!("Object selected was not a viewport.").as_ref());
        return Some(Task::none());
    }
    place(app, i, command, viewport, units, point, name);
    Some(Task::none())
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "_VIEWMARKPLACE ",
    start: start_place
});

/// Places the title or the bar of `viewport` at `point`, or below it.
fn place(
    app: &mut OpenCADStudio,
    i: usize,
    command: &'static str,
    viewport: Handle,
    units: Units,
    point: Option<(f64, f64)>,
    name: &str,
) -> Option<Handle> {
    let scene = &app.tabs[i].scene;
    let Some(EntityType::Viewport(vp)) = scene.session.document.get_entity(viewport) else {
        return None;
    };
    let unit = paper_unit(scene);
    let (left, bottom) = (vp.center.x - vp.width / 2.0, vp.center.y - vp.height / 2.0);
    let width = vp.width;
    let (block, tags, members, kind, length) = if command == BAR {
        let target = (view_mark::BAR_LENGTH_MM * unit).min(width);
        let bar = scene.viewport_bar(viewport, target, units)?;
        let kind = Kind::Bar {
            units,
            target,
            length: bar.length,
        };
        (
            view_mark::BAR_BLOCK,
            &view_mark::BAR_TAGS[..],
            view_mark::bar_block(),
            kind,
            bar.length,
        )
    } else {
        let tags = &[view_mark::TITLE_TAG, view_mark::SCALE_TAG][..];
        (
            view_mark::TITLE_BLOCK,
            tags,
            view_mark::title_block(),
            Kind::Title,
            unit,
        )
    };
    let known = scene.session.document.block_records.get(block).is_some();
    if known && !view_mark::has_tags(&scene.session.document, block, tags) {
        let tags = tags.join(", ");
        app.command_line.push_error(&crate::tf!(
            "{command}: the block {block} has no attributes {tags}. Add them, or rename the block."
        ));
        return None;
    }
    // Beside the title when there is room for both, else under it.
    let (x, y) = point.unwrap_or_else(|| {
        if command != BAR {
            (left, bottom - BELOW_MM * unit)
        } else if width >= (view_mark::TITLE_LENGTH_MM + 10.0) * unit + length {
            (left + width - length, bottom - BELOW_MM * unit)
        } else {
            (left, bottom - UNDER_TITLE_MM * unit)
        }
    });
    app.push_undo_snapshot(i, command);
    if !known {
        app.tabs[i]
            .scene
            .define_block_raw(block, Vector3::ZERO, members);
    }
    let scene = &mut app.tabs[i].scene;
    if command == TITLE && !name.trim().is_empty() {
        view_mark::set_viewport_name(&mut scene.session.document, viewport, name);
        scene.bump_entities(&[(viewport, ChangeKind::Modified)]);
    }
    let insert = Insert::new(block, Vector3::new(x, y, 0.0)).with_scale(length, unit, unit);
    let insert = with_attributes(&scene.session.document, insert, unit);
    let handle = app.commit_entity_handle_with_units(EntityType::Insert(Box::new(insert)), false)?;
    let scene = &mut app.tabs[i].scene;
    Mark { viewport, kind }.write(&mut scene.session.document, handle);
    // The link in place, the values come as they do after any later edit.
    scene.bump_entities(&[
        (viewport, ChangeKind::Modified),
        (handle, ChangeKind::Modified),
    ]);
    app.refresh_properties();
    Some(handle)
}

/// Whether the block of a title or a detail circle can be used: it is not in the
/// drawing yet, or has the attributes that the program fills in.
pub(in crate::app) fn usable_block(scene: &Scene, block: &str, tags: &[&str]) -> bool {
    let document = &scene.session.document;
    document.block_records.get(block).is_none() || view_mark::has_tags(document, block, tags)
}

/// Gives the new detail `viewport` its name with a title under it, centred,
/// and draws the circle round the part it shows, with its `letter`: on the
/// sheet over the viewport `parent`, or in the model without one. Part of the
/// caller's undo step.
pub(in crate::app) fn mark_detail(
    app: &mut OpenCADStudio,
    i: usize,
    viewport: Handle,
    parent: Option<Handle>,
    letter: &str,
    name: &str,
) {
    let unit = paper_unit(&app.tabs[i].scene);
    let scene = &mut app.tabs[i].scene;
    let Some(EntityType::Viewport(vp)) = scene.session.document.get_entity(viewport) else {
        return;
    };
    let below = Vector3::new(
        vp.center.x - view_mark::TITLE_LENGTH_MM * unit / 2.0,
        vp.center.y - vp.height / 2.0 - BELOW_MM * unit,
        0.0,
    );
    for (block, members) in [
        (view_mark::TITLE_BLOCK, view_mark::title_block()),
        (view_mark::DETAIL_BLOCK, view_mark::detail_block()),
    ] {
        if scene.session.document.block_records.get(block).is_none() {
            scene.define_block_raw(block, Vector3::ZERO, members);
        }
    }
    view_mark::set_viewport_name(&mut scene.session.document, viewport, name);
    let title = Insert::new(view_mark::TITLE_BLOCK, below).with_scale(unit, unit, unit);
    let title = with_attributes(&scene.session.document, title, unit);
    let mut changes = vec![(viewport, ChangeKind::Modified)];
    if let Some(title) = app.commit_entity_handle_with_units(EntityType::Insert(Box::new(title)), false) {
        let kind = Kind::Title;
        let document = &mut app.tabs[i].scene.session.document;
        Mark { viewport, kind }.write(document, title);
        changes.push((title, ChangeKind::Modified));
    }
    let layer = app.tabs[i].active_layer.clone();
    let scene = &mut app.tabs[i].scene;
    if let Some((centre, radius)) = scene.detail_circle(viewport, parent) {
        let at = Vector3::new(centre.x, centre.y, 0.0);
        let circle =
            Insert::new(view_mark::DETAIL_BLOCK, at).with_scale(radius, radius, radius);
        // The model has no millimetres of paper: the letter goes by the circle.
        let height_unit = match parent {
            Some(_) => unit,
            None => radius * 0.3 / view_mark::DETAIL_LETTER_MM,
        };
        let mut circle = with_attributes(&scene.session.document, circle, height_unit);
        circle.common.layer = layer;
        let height = view_mark::DETAIL_LETTER_MM * height_unit;
        // Up and to the right, clear of the circle; text starts at its baseline.
        let away = (radius + 0.8 * height) * std::f64::consts::FRAC_1_SQRT_2;
        let beside = Vector3::new(centre.x + away, centre.y + away - height * 0.25, 0.0);
        for attribute in &mut circle.attributes {
            attribute.insertion_point = beside;
            attribute.alignment_point = beside;
        }
        view_mark::set_attribute(&mut circle, view_mark::DETAIL_TAG, letter);
        let circle = EntityType::Insert(Box::new(circle));
        let handle = match parent {
            Some(_) => scene.add_entity(circle),
            None => scene.add_entity_to_model_space(circle),
        };
        if !handle.is_null() {
            let kind = Kind::Detail { parent };
            Mark { viewport, kind }.write(&mut scene.session.document, handle);
            changes.push((handle, ChangeKind::Modified));
        }
    }
    app.tabs[i].scene.bump_entities(&changes);
    app.refresh_properties();
}

/// The letters beside the detail circles of the drawing.
pub(in crate::app) fn detail_letters(scene: &Scene) -> Vec<String> {
    let entities = scene.session.document.entities();
    entities
        .filter_map(|entity| match entity {
            EntityType::Insert(insert) => match Mark::of(insert)?.kind {
                Kind::Detail { .. } => {
                    view_mark::attribute_value(insert, view_mark::DETAIL_TAG).map(str::to_string)
                }
                _ => None,
            },
            _ => None,
        })
        .collect()
}

/// `insert` with an attribute for each definition of its block. The bar is
/// stretched along X only, and its numbers must not be.
fn with_attributes(document: &document::Document, mut insert: Insert, unit: f64) -> Insert {
    let transform = crate::scene::render_graph::insert_transform(document, &insert);
    let definitions = document.entities_in_block(&insert.block_name);
    let attributes = definitions.filter_map(|entity| match entity {
        EntityType::AttributeDefinition(definition) => {
            let mut attribute = AttributeEntity::from_definition(definition, None);
            attribute.insertion_point = transform.apply(definition.insertion_point);
            attribute.alignment_point = transform.apply(definition.alignment_point);
            attribute.height = definition.height * unit;
            Some(attribute)
        }
        _ => None,
    });
    insert.attributes = attributes.collect();
    insert
}

impl OpenCADStudio {
    /// Adds the row with the name of `viewports`, at the top of the section
    /// that says whether they are on. A sheet's own viewport has none.
    pub(in crate::app) fn add_viewport_name_row(
        &self,
        i: usize,
        viewports: &[Handle],
        sections: &mut [PropSection],
    ) {
        let scene = &self.tabs[i].scene;
        if viewports
            .iter()
            .any(|one| scene.is_sheet_viewport_handle(*one))
        {
            return;
        }
        let mut names = viewports
            .iter()
            .map(|one| view_mark::viewport_name(&scene.session.document, *one));
        let Some(first) = names.next() else {
            return;
        };
        let shown = if names.all(|name| name == first) {
            first
        } else {
            VARIES_LABEL.to_string()
        };
        let section = sections
            .iter_mut()
            .find(|section| section.props.iter().any(|row| row.field == "vp_on"));
        if let Some(section) = section {
            section.props.insert(
                0,
                Property {
                    label: crate::t!("Name").into_owned(),
                    field: VIEWPORT_NAME_FIELD,
                    value: PropValue::PlainText(shown),
                },
            );
        }
    }

    /// Gives the viewports among `handles` the name `name`.
    pub(in crate::app) fn rename_viewports(&mut self, i: usize, handles: &[Handle], name: &str) {
        let viewports = self.tabs[i].scene.without_sheet_viewports(handles);
        if viewports.is_empty() || name == VARIES_LABEL {
            return;
        }
        self.push_undo_snapshot(i, "CHPROP");
        let scene = &mut self.tabs[i].scene;
        for viewport in &viewports {
            view_mark::set_viewport_name(&mut scene.session.document, *viewport, name);
        }
        let changes: Vec<_> = viewports
            .iter()
            .map(|one| (*one, ChangeKind::Modified))
            .collect();
        scene.bump_entities(&changes);
        self.tabs[i].dirty = true;
        self.refresh_properties();
    }
}

#[cfg(test)]
#[path = "view_marks_tests.rs"]
mod tests;
