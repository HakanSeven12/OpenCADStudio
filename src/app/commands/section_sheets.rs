//! SECTIONSHEETS carried out: the sections are cut along the alignment,
//! drawn in cells and laid out on sheets, and each sheet becomes a layout
//! `<set> 01`, `<set> 02` .., all as one undo step. A rebuild takes the
//! place of what the set drew before (never what the user added on a
//! sheet), numbers every sheet again, and removes the set's layouts it no
//! longer needs if nothing else is on them. The settings are kept on the
//! set's own objects, so REBUILD makes it again after the surfaces change.

use std::sync::atomic::{AtomicBool, AtomicUsize};

use document::objects::ObjectType;
use document::xdata::XDataValue;
use document::{EntityType, Handle};
use iced::Task;

use super::conform_surface::today;
use crate::app::{Message, OpenCADStudio};
use crate::modules::civil::section_sheets::{self as ss, entities, layout_name, parse, title_block, Command, Request, APP, MOST_SHEETS, NAME};
use crate::modules::civil::sections::sheet::cell::build;
use crate::modules::civil::sections::sheet::layout::{layout, Sheets};
use crate::ui::window::section_sheets::{SectionSheetsMsg, State, SurfaceRow};

/// Marks the record that keeps the set's command line.
const LINE: &str = "LINE";
/// XDATA strings are at most 255 characters.
const CHUNK: usize = 240;

fn set_of(e: &EntityType) -> Option<(String, Vec<String>)> {
    let record = e.common().extended_data.records().iter().find(|r| r.application_name == APP)?;
    let strings: Vec<String> = record.values.iter().filter_map(|v| if let XDataValue::String(s) = v { Some(s.clone()) } else { None }).collect();
    let (name, rest) = strings.split_first()?;
    Some((name.clone(), rest.to_vec()))
}

/// The set's objects already in the drawing.
fn objects_of(doc: &document::Document, set: &str) -> Vec<Handle> {
    doc.entities().filter(|e| set_of(e).is_some_and(|(n, _)| n.eq_ignore_ascii_case(set))).map(|e| e.common().handle).collect()
}

/// The command line the set was made with.
fn kept_line(doc: &document::Document, set: &str) -> Option<String> {
    doc.entities().find_map(|e| {
        let (name, rest) = set_of(e)?;
        (name.eq_ignore_ascii_case(set) && rest.first().map(String::as_str) == Some(LINE)).then(|| rest[1..].concat())
    })
}

/// The paper layouts named as sheets of `set`: `<set> <digits>`.
fn layouts_of(doc: &document::Document, set: &str) -> Vec<(String, Handle)> {
    let prefix = format!("{} ", set.to_lowercase());
    doc.objects
        .values()
        .filter_map(|o| match o {
            ObjectType::Layout(l) => {
                let lower = l.name.to_lowercase();
                let digits = lower.strip_prefix(&prefix)?;
                (!digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit())).then(|| (l.name.clone(), l.block_record))
            }
            _ => None,
        })
        .collect()
}

fn block_record_of(doc: &document::Document, layout: &str) -> Option<Handle> {
    doc.objects.values().find_map(|o| match o {
        ObjectType::Layout(l) if l.name.eq_ignore_ascii_case(layout) => Some(l.block_record),
        _ => None,
    })
}

impl OpenCADStudio {
    /// Works out the sheets of `request` on drawing `i`.
    fn section_sheets_work_out(&self, i: usize, request: &Request) -> Result<Sheets, String> {
        let prepared = self.sections_prepare(i, &request.stations, &request.surfaces())?;
        let results = prepared.work.run(&prepared.line, &AtomicUsize::new(0), &AtomicBool::new(false))?;
        let cells: Vec<_> = results.sections.iter().map(|s| build(s, prepared.line.shown(s.chainage), &request.spec)).collect();
        let sheets = layout(&cells, &request.spec, &request.title, &today(), request.block.is_none())?;
        if sheets.sheets.len() > MOST_SHEETS {
            return Err(crate::tf!("{} sheets are too many (at most {}): use a longer interval or a smaller scale.", sheets.sheets.len(), MOST_SHEETS).into_owned());
        }
        Ok(sheets)
    }

    /// Gives layout `name` a page of `paper` millimetres, plotted 1:1.
    fn section_sheets_page(&mut self, i: usize, name: &str, paper: [f64; 2]) {
        use document::objects::{PlotRotation, ScaledType};
        let plot_style = self.plot_style_panel.active_plot_style.as_ref().map(|s| s.name.clone()).unwrap_or_default();
        for object in self.tabs[i].scene.session.document.objects.values_mut() {
            let ObjectType::Layout(layout) = object else { continue };
            if layout.name != name {
                continue;
            }
            crate::scene::apply_default_page_setup(layout, &plot_style);
            let [w, h] = paper;
            // The paper as the device holds it, turned a quarter for landscape.
            if w >= h {
                (layout.paper_width, layout.paper_height) = (h, w);
                layout.plot_rotation = PlotRotation::Degrees90.to_code();
            } else {
                (layout.paper_width, layout.paper_height) = (w, h);
                layout.plot_rotation = PlotRotation::None.to_code();
            }
            layout.paper_size = String::new();
            layout.plot_scale_type = ScaledType::OneToOne.to_code();
            layout.min_limits = (0.0, 0.0);
            layout.max_limits = (w, h);
            layout.min_extents = (0.0, 0.0, 0.0);
            layout.max_extents = (w, h, 0.0);
            layout.raw_plot_settings_codes = None;
            break;
        }
        self.tabs[i].scene.ensure_sheet_viewport(name);
        self.tabs[i].scene.invalidate_display_plot_style();
    }

    /// Makes the sheets of `request`, or makes them again.
    fn section_sheets_make(&mut self, i: usize, request: &Request) -> Result<(), String> {
        let set = request.set_name();
        crate::app::symbol_names::validated_symbol_name(&layout_name(&set, 1, 1), "a layout name").map_err(|e| e.to_string())?;
        if let Some(block) = &request.block {
            if !self.tabs[i].scene.session.document.block_records.iter().any(|r| r.name.eq_ignore_ascii_case(block)) {
                return Err(crate::tf!("no block named \"{}\" for the title block: insert it into the drawing once, then run again.", block).into_owned());
            }
        }
        let sheets = self.section_sheets_work_out(i, request)?;
        let last = sheets.sheets.last().map_or(1, |s| s.number);
        let names: Vec<String> = sheets.sheets.iter().map(|s| layout_name(&set, s.number, last)).collect();
        let before = layouts_of(&self.tabs[i].scene.session.document, &set);
        let old = objects_of(&self.tabs[i].scene.session.document, &set);
        self.push_undo_snapshot(i, NAME);
        self.tabs[i].scene.erase_entities(&old);
        for layer in [ss::LAYER_FRAME, ss::LAYER_LINES, ss::LAYER_TABLE, ss::LAYER_TEXT] {
            self.ensure_layer(i, layer);
        }
        let line = request.line();
        for (k, (sheet, name)) in sheets.sheets.iter().zip(&names).enumerate() {
            if block_record_of(&self.tabs[i].scene.session.document, name).is_none() {
                self.tabs[i].scene.add_layout(name).map_err(|e| crate::tf!("unable to add layout \"{}\": {}", name, e).into_owned())?;
                // Our sheet holds the sections itself: no viewport onto the model.
                self.tabs[i].scene.layout_setup.unopened_layouts.remove(name);
            }
            self.section_sheets_page(i, name, request.spec.paper);
            let owner = block_record_of(&self.tabs[i].scene.session.document, name).ok_or_else(|| crate::tf!("unable to add layout \"{}\"", name).into_owned())?;
            let mut made = entities(sheet);
            if let Some(block) = &request.block {
                let mut insert = title_block(block, request.spec.margin);
                let doc = &self.tabs[i].scene.session.document;
                insert.attributes = ocs_session::attributes::attributes_from_definitions(doc, &insert, |d| sheet.fields.iter().find(|(tag, _)| tag.eq_ignore_ascii_case(&d.tag)).map(|(_, v)| v.clone()));
                made.push(EntityType::Insert(insert));
            }
            for e in &mut made {
                e.common_mut().owner_handle = owner;
            }
            let handles = self.tabs[i].scene.add_entities(made);
            for (n, h) in handles.iter().enumerate() {
                let mut values = vec![XDataValue::String(set.clone())];
                // The first object of the first sheet keeps the settings.
                if k == 0 && n == 0 {
                    values.push(XDataValue::String(LINE.into()));
                    let chars: Vec<char> = line.chars().collect();
                    values.extend(chars.chunks(CHUNK).map(|c| XDataValue::String(c.iter().collect())));
                }
                ocs_model::entities::dispatch::set_entity_xdata(&mut self.tabs[i].scene.session.document, *h, APP, Some(values));
                if matches!(self.tabs[i].scene.session.document.get_entity(*h), Some(EntityType::Insert(_))) {
                    crate::scene::Scene::adopt_attributes(&mut self.tabs[i].scene.session.document, *h);
                }
            }
        }
        // The set's layouts it no longer needs: removed when nothing but
        // their sheet is on them, kept and said otherwise.
        let mut kept = Vec::new();
        for (name, owner) in before.into_iter().filter(|(n, _)| !names.iter().any(|m| m.eq_ignore_ascii_case(n))) {
            let doc = &self.tabs[i].scene.session.document;
            let others = doc.entities().any(|e| e.common().owner_handle == owner && !matches!(e, EntityType::Viewport(_)));
            if others {
                kept.push(name);
            } else {
                self.tabs[i].scene.delete_layout(&name);
            }
        }
        self.tabs[i].dirty = true;
        self.tabs[i].scene.bump_geometry();
        self.refresh_properties();
        for note in &sheets.notes {
            self.command_line.push_info(&format!("{NAME}: {note}"));
        }
        if !kept.is_empty() {
            self.command_line.push_info(&crate::tf!("{}: no longer a sheet of the set, kept because something else is on it: {}.", NAME, kept.join(", ")));
        }
        let (first, last_name) = (names.first().cloned().unwrap_or_default(), names.last().cloned().unwrap_or_default());
        let sections: usize = sheets.sheets.iter().map(|s| s.chainages.len()).sum();
        self.command_line.push_info(&crate::tf!("{}: \"{}\": {} section(s) on {} sheet(s), layouts {} to {}.", NAME, set, sections, names.len(), first, last_name));
        Ok(())
    }

    /// Makes set `set` again with the settings it was made with.
    fn section_sheets_rebuild(&mut self, i: usize, set: &str) -> Result<(), String> {
        let line = kept_line(&self.tabs[i].scene.session.document, set).ok_or_else(|| crate::tf!("no set of sheets named \"{}\" in this drawing.", set).into_owned())?;
        match parse(&line)? {
            Command::Make(request) => self.section_sheets_make(i, &request),
            Command::Rebuild(_) => Err(crate::tf!("no set of sheets named \"{}\" in this drawing.", set).into_owned()),
        }
    }

    /// Opens the panel with the drawing's alignments, surfaces, groups,
    /// blocks and sets; what was typed before stays.
    fn open_section_sheets(&mut self, i: usize) {
        let doc = &self.tabs[i].scene.session.document;
        let mut surfaces: Vec<String> = super::surfaces::surfaces(doc).into_iter().map(|(n, _)| n).collect();
        surfaces.extend(crate::entities::corridor::unplaced_surfaces(doc).into_iter().map(|(n, _)| n));
        surfaces.dedup();
        let alignments: Vec<String> = super::conform_surface::alignments(doc).into_iter().map(|(n, _)| n).collect();
        let groups: Vec<String> = super::section_volumes::groups(doc).into_iter().map(|g| g.0).collect();
        let mut blocks: Vec<String> = doc.block_records.iter().map(|r| r.name.clone()).filter(|n| !n.starts_with('*')).collect();
        blocks.sort();
        let sets = self.section_sheet_sets(i);
        let kept = self.dialogs.section_sheets_dialog.take().unwrap_or_else(|| State { rows: vec![SurfaceRow { drawn: true, row: true, ..SurfaceRow::default() }], first: "1".into(), ..State::default() });
        let alignment = kept.alignment.clone().filter(|a| alignments.contains(a)).or_else(|| (alignments.len() == 1).then(|| alignments[0].clone()));
        let set = kept.set.clone().filter(|s| sets.contains(s));
        self.dialogs.section_sheets_dialog = Some(State { alignments, alignment, surfaces, groups, blocks, sets, set, error: None, ..kept });
        self.active_modal = Some(crate::app::ModalKind::SectionSheets);
    }

    /// A field or button of the panel.
    pub(in crate::app) fn update_section_sheets(&mut self, msg: SectionSheetsMsg) -> Task<Message> {
        use SectionSheetsMsg as M;
        let i = self.active_tab;
        let outcome = match msg {
            M::Make => match self.dialogs.section_sheets_dialog.as_ref().map(State::request) {
                Some(Ok(request)) => self.section_sheets_make(i, &request).map(|()| true),
                Some(Err(e)) => Err(e),
                None => Ok(false),
            },
            M::Rebuild => match self.dialogs.section_sheets_dialog.as_ref().and_then(|s| s.set.clone()) {
                Some(set) => self.section_sheets_rebuild(i, &set).map(|()| true),
                None => Ok(false),
            },
            M::Load => {
                let set = self.dialogs.section_sheets_dialog.as_ref().and_then(|s| s.set.clone());
                let line = set.and_then(|set| kept_line(&self.tabs[i].scene.session.document, &set));
                match line.map(|l| parse(&l)) {
                    Some(Ok(Command::Make(request))) => {
                        if let Some(state) = &mut self.dialogs.section_sheets_dialog {
                            state.load(&request);
                        }
                        Ok(false)
                    }
                    Some(Err(e)) => Err(e),
                    _ => Ok(false),
                }
            }
            field => {
                if let Some(state) = &mut self.dialogs.section_sheets_dialog {
                    state.update(field);
                }
                Ok(false)
            }
        };
        match outcome {
            Ok(true) => self.active_modal = None,
            Ok(false) => {}
            Err(e) => {
                self.command_line.push_error(&format!("{NAME}: {e}"));
                if let Some(state) = &mut self.dialogs.section_sheets_dialog {
                    state.error = Some(e);
                }
            }
        }
        Task::none()
    }

    /// The sets of sheets in drawing `i`, by name.
    pub(in crate::app) fn section_sheet_sets(&self, i: usize) -> Vec<String> {
        let doc = &self.tabs[i].scene.session.document;
        let mut out: Vec<String> = doc.entities().filter_map(|e| set_of(e).filter(|(_, rest)| rest.first().map(String::as_str) == Some(LINE)).map(|(n, _)| n)).collect();
        out.sort();
        out.dedup();
        out
    }
}

fn start_section_sheets(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    if command_text.split_whitespace().nth(1).is_none() {
        app.open_section_sheets(i);
        return Some(app.finish_dispatch(command_text));
    }
    let outcome = parse(command_text).and_then(|command| match command {
        Command::Make(request) => app.section_sheets_make(i, &request),
        Command::Rebuild(set) => app.section_sheets_rebuild(i, &set),
    });
    if let Err(e) = outcome {
        app.command_line.push_error(&format!("{NAME}: {e}"));
    }
    Some(Task::none())
}

inventory::submit!(crate::app::commands::AppCommandMatch {
    matches: |cmd| cmd.split_whitespace().next().is_some_and(|verb| verb.eq_ignore_ascii_case(NAME)),
    start: start_section_sheets,
});

#[cfg(test)]
#[path = "section_sheets_tests.rs"]
mod tests;
