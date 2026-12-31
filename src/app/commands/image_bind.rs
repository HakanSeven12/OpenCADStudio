//! `IMAGEBIND`: attached images become pictures stored in the drawing.
//!
//! The files are read and the pictures made off the UI thread. When the
//! drawing would grow a lot, the command asks first.

use std::collections::BTreeSet;

use document::entities::RasterImage;
use document::{EntityType, Handle};
use iced::Task;

use crate::app::{Message, OpenCADStudio};
use crate::command::{CadCommand as _, PromptAnswers, PromptFlow, PromptStep, ScriptPromptCommand};
use crate::io::image_store::{store_images, Outcome, StoreError, Stored};
use crate::modules::annotate::annotation_scale::AnnotationScaleSelectionCommand;
use crate::ui::messages::{ImageBind, ImageMsg};

pub(in crate::app) const IMAGE_BIND_TASK: &str = "IMAGEBIND";

/// The bytes that a drawing may grow by without a question.
const UNASKED: u64 = 50_000_000;
/// The longest side, in pixels, that a limit can set.
const LIMITS: std::ops::RangeInclusive<u32> = 16..=30_000;

/// Why an image stays attached.
#[derive(Clone, Copy, PartialEq)]
enum Left {
    Locked,
    InBlock,
    Missing,
    Unreadable,
    NotFlat,
    Hidden,
    Changed,
}

impl Left {
    const ALL: [Self; 7] = [
        Self::Locked,
        Self::InBlock,
        Self::Missing,
        Self::Unreadable,
        Self::NotFlat,
        Self::Hidden,
        Self::Changed,
    ];

    fn reason(self) -> String {
        match self {
            Self::Locked => crate::tr!("image-bind", "locked"),
            Self::InBlock => crate::tr!("image-bind", "in-block"),
            Self::Missing => crate::tr!("image-bind", "missing"),
            Self::Unreadable => crate::tr!("image-bind", "unreadable"),
            Self::NotFlat => crate::tr!("image-bind", "not-flat"),
            Self::Hidden => crate::tr!("image-bind", "hidden"),
            Self::Changed => crate::tr!("image-bind", "changed"),
        }
    }
}

fn file_name(image: &RasterImage) -> String {
    let name = image
        .file_path
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or_default();
    name.to_string()
}

/// One line for each reason, with the names of the files.
fn left_lines(left: &[(Left, String)]) -> Vec<String> {
    const SHOWN: usize = 5;
    let line = |reason: Left| {
        let of_it = || left.iter().filter(|(of, _)| *of == reason);
        let names: BTreeSet<&str> = of_it().map(|(_, name)| name.as_str()).collect();
        let mut shown: Vec<&str> = names.iter().copied().take(SHOWN).collect();
        if names.len() > SHOWN {
            shown.push("…");
        }
        let count = of_it().count();
        (count > 0).then(|| {
            crate::tr!(
                "image-bind",
                "left",
                count = count.to_string(),
                reason = reason.reason(),
                names = shown.join(", ")
            )
        })
    };
    Left::ALL.into_iter().filter_map(line).collect()
}

fn megabytes(bytes: u64) -> String {
    format!("{:.1}", (bytes as f64 / 1e6).max(0.1))
}

/// `message` again in half a second.
fn again(message: Message) -> Task<Message> {
    let wait = crate::app::update::rest(std::time::Duration::from_millis(500));
    Task::perform(wait, move |()| message)
}

impl OpenCADStudio {
    /// `IMAGEBIND [ALL] [YES | <longest side in pixels>]`: the selected images,
    /// or all of the drawing. The last word answers the question about size.
    fn dispatch_image_bind(&mut self, cmd: &str, i: usize) -> Option<Task<Message>> {
        let mut words = cmd.split_whitespace();
        words.next().filter(|name| *name == IMAGE_BIND_TASK)?;
        let (mut all, mut allowed, mut longest_side) = (false, Some(UNASKED), None);
        for word in words {
            let word = word.trim_start_matches('_');
            match word.parse().ok().filter(|side| LIMITS.contains(side)) {
                Some(side) => (allowed, longest_side) = (None, Some(side)),
                None if word.eq_ignore_ascii_case("ALL") => all = true,
                None if word.eq_ignore_ascii_case("YES") => allowed = None,
                None => {
                    self.command_line
                        .push_error(&crate::tr!("image-bind", "usage"));
                    return Some(Task::none());
                }
            }
        }
        let scene = &self.tabs[i].scene;
        let document = &scene.session.document;
        let selected = scene.selected_handles_in_order();
        if !all && selected.is_empty() {
            let command = AnnotationScaleSelectionCommand::objects(IMAGE_BIND_TASK);
            self.command_line.push_info(&command.prompt());
            self.tabs[i].active_cmd = Some(Box::new(command));
            return Some(self.finish_dispatch(cmd));
        }
        let attached: Vec<&RasterImage> = if all {
            document.entities().filter_map(raster).collect()
        } else {
            let entities = selected
                .iter()
                .filter_map(|handle| document.get_entity(*handle));
            entities.filter_map(raster).collect()
        };
        if attached.is_empty() {
            let none = if all {
                crate::tr!("image-bind", "none")
            } else {
                crate::tr!("image-bind", "none-selected")
            };
            self.command_line.push_error(&none);
            return Some(Task::none());
        }

        let layouts = scene.session.layout_block_handles();
        let (mut images, mut left) = (Vec::new(), Vec::new());
        for image in attached {
            let (handle, owner) = (image.common.handle, image.common.owner_handle);
            if !owner.is_null() && !layouts.contains(&owner) {
                left.push((Left::InBlock, file_name(image)));
            } else if scene.keeps_attached_image(handle) {
                left.push((Left::Locked, file_name(image)));
            } else {
                images.push(image.clone());
            }
        }
        let left = left_lines(&left);
        if images.is_empty() {
            self.report_images_left(&left);
            return Some(Task::none());
        }
        let (tab_id, generation) = (self.tabs[i].id, self.tabs[i].document_generation);
        self.file_jobs.pending_image_reads += 1;
        let progress = std::sync::Arc::<std::sync::atomic::AtomicU16>::default();
        Some(crate::app::update::file::background_task_with_progress(
            IMAGE_BIND_TASK,
            Some(progress.clone()),
            move || store_images(images, longest_side, allowed, &progress),
            move |outcome| {
                Message::Image(ImageMsg::BindRead(Box::new(ImageBind {
                    tab_id,
                    generation,
                    all,
                    left,
                    outcome,
                })))
            },
        ))
    }

    /// The end of the worker: ask, or put the pictures in place. Waits while
    /// a command runs in the drawing, which neither may break.
    pub(in crate::app) fn finish_image_bind(&mut self, read: Box<ImageBind>) -> Task<Message> {
        let tab = self
            .tabs
            .iter()
            .position(|tab| tab.id == read.tab_id && tab.document_generation == read.generation);
        let asks = matches!(read.outcome, Outcome::TooLarge { .. });
        if tab.is_some_and(|i| self.tabs[i].active_cmd.is_some() || (asks && i != self.active_tab))
        {
            return again(Message::Image(ImageMsg::BindRead(read)));
        }
        self.file_jobs.pending_image_reads = self.file_jobs.pending_image_reads.saturating_sub(1);
        let Some(i) = tab else {
            return Task::none();
        };
        match read.outcome {
            Outcome::TooLarge { count, bytes } => self.ask_image_bind(i, read.all, count, bytes),
            Outcome::Stored(stored) => self.store_attached_images(i, stored, read.left),
        }
        Task::none()
    }

    fn ask_image_bind(&mut self, i: usize, all: bool, count: usize, bytes: u64) {
        let line = if all { "IMAGEBIND ALL" } else { "IMAGEBIND" };
        let question = crate::tr!(
            "image-bind",
            "ask",
            count = count.to_string(),
            size = megabytes(bytes)
        );
        let limit = crate::tr!("image-bind", "limit");
        let answered = move |answers: &[String]| {
            let mut q = PromptAnswers::new(answers);
            let options = [("Yes", "Y"), ("No", "N"), ("Limit", "L")];
            Ok(match q.keyword(question.clone(), Some("Y"), &options)? {
                "Y" => PromptStep::Run(format!("{line} YES")),
                "N" => PromptStep::Finish,
                _ => match q.number(limit.clone(), 4000.0)? as u32 {
                    side if LIMITS.contains(&side) => PromptStep::Run(format!("{line} {side}")),
                    _ => PromptStep::Retry("Invalid input."),
                },
            })
        };
        let flow: PromptFlow =
            Box::new(move |answers| answered(answers).unwrap_or_else(|step: PromptStep| step));
        let command = ScriptPromptCommand::new("IMAGEBIND", flow);
        self.command_line.push_info(&command.prompt());
        self.command_line.set_step_options(command.options());
        self.tabs[i].active_cmd = Some(Box::new(command));
    }

    fn store_attached_images(&mut self, i: usize, stored: Vec<Stored>, mut lines: Vec<String>) {
        let mut left = Vec::new();
        let mut frames = Vec::new();
        let (mut bytes, mut see_through, mut coarser) = (0, false, false);
        for Stored { attached, frame } in stored {
            let handle = attached.common.handle;
            let scene = &self.tabs[i].scene;
            let now = scene.session.document.get_entity(handle).and_then(raster);
            let frame = match frame {
                Ok(_) if now != Some(&attached) => Err(Left::Changed),
                Ok(_) if scene.keeps_attached_image(handle) => Err(Left::Locked),
                Ok(frame) => Ok(frame),
                Err(StoreError::NotFlat) => Err(Left::NotFlat),
                Err(StoreError::Hidden) => Err(Left::Hidden),
                Err(StoreError::Missing) => Err(Left::Missing),
                Err(StoreError::Unreadable(_)) => Err(Left::Unreadable),
            };
            match frame {
                Ok(frame) => {
                    bytes += frame.bytes;
                    see_through |= frame.see_through;
                    coarser |= frame.coarser;
                    frames.push((handle, frame.ole));
                }
                Err(reason) => left.push((reason, file_name(&attached))),
            }
        }
        if !frames.is_empty() {
            self.push_undo_snapshot(i, "IMAGEBIND");
            let handles: Vec<Handle> = frames.iter().map(|(handle, _)| *handle).collect();
            let count = self.tabs[i].scene.replace_attached_images(frames);
            for handle in handles {
                self.ole_frame_placed(i, handle);
            }
            self.tabs[i].dirty = true;
            self.refresh_properties();
            self.command_line.push_output(&crate::tr!(
                "image-bind",
                "embedded",
                count = count.to_string(),
                size = megabytes(bytes)
            ));
            if see_through {
                self.command_line
                    .push_output(&crate::tr!("image-bind", "see-through"));
            }
            if coarser {
                self.command_line
                    .push_output(&crate::tr!("image-bind", "coarser"));
            }
        }
        lines.extend(left_lines(&left));
        self.report_images_left(&lines);
    }

    fn report_images_left(&mut self, lines: &[String]) {
        for line in lines {
            self.command_line.push_warning(line);
        }
    }
}

fn raster(entity: &EntityType) -> Option<&RasterImage> {
    match entity {
        EntityType::RasterImage(image) => Some(image),
        _ => None,
    }
}

inventory::submit!(crate::command::CommandRegistration {
    names: &["IMAGEBIND"]
});

inventory::submit!(crate::app::commands::AppCommandFamily {
    order: 265,
    dispatch: |app, cmd, i| app.dispatch_image_bind(cmd, i),
});

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::command_line::CommandLineMsg;
    use crate::ui::messages::HistoryMsg;
    use document::objects::ObjectType;
    use document::types::Vector3;

    fn drawing() -> OpenCADStudio {
        let mut app = OpenCADStudio::new_for_test();
        let response = app.automation_op(r#"{"op":"new"}"#);
        assert_eq!(response["ok"], true, "{response}");
        app
    }

    /// A folder with the files `a.png`, a picture of 4 x 2 pixels, and
    /// `large.bmp`, the head of one of 5000 x 4000.
    fn folder() -> tempfile::TempDir {
        let folder = tempfile::tempdir().unwrap();
        image::RgbImage::new(4, 2)
            .save(folder.path().join("a.png"))
            .unwrap();
        let mut head = b"BM\0\0\0\0\0\0\0\0\x36\0\0\0\x28\0\0\0".to_vec();
        head.extend(5000u32.to_le_bytes());
        head.extend(4000u32.to_le_bytes());
        head.extend([1, 0, 24, 0]);
        head.resize(54, 0);
        std::fs::write(folder.path().join("large.bmp"), head).unwrap();
        folder
    }

    fn image(folder: &tempfile::TempDir, file: &str, x: f64) -> EntityType {
        let path = folder.path().join(file);
        let at = Vector3::new(x, 0.0, 0.0);
        let image = RasterImage::with_size(&path.to_string_lossy(), at, 4.0, 2.0, 40.0, 20.0);
        EntityType::RasterImage(Box::new(image))
    }

    fn add(app: &mut OpenCADStudio, entity: EntityType) -> Handle {
        app.tabs[0].scene.add_entity(entity)
    }

    fn entity(app: &OpenCADStudio, handle: Handle) -> EntityType {
        app.tabs[0]
            .scene
            .session
            .document
            .get_entity(handle)
            .unwrap()
            .clone()
    }

    fn attached(app: &OpenCADStudio, handle: Handle) -> bool {
        raster(&entity(app, handle)).is_some()
    }

    fn run(app: &mut OpenCADStudio, line: &str) {
        let task = app.run_one_command_line(line);
        app.drive_headless_task(task).unwrap();
    }

    fn answer(app: &mut OpenCADStudio, text: &str) {
        app.command_line.input = text.into();
        let task = app.update(Message::CommandLine(CommandLineMsg::Submit));
        app.drive_headless_task(task).unwrap();
    }

    /// Whether the right-click menu of the selection has `command`.
    fn offers(app: &mut OpenCADStudio, command: &str) -> bool {
        use crate::ui::popup::context_menu::{MenuAction, MenuRow};
        app.note_object_menus();
        app.current_context_menu().rows.iter().any(|row| match row {
            MenuRow::Item(item) => {
                matches!(&item.action, MenuAction::Command(line) if line == command)
            }
            _ => false,
        })
    }

    fn said(app: &OpenCADStudio) -> String {
        app.command_line.history_plain_text()
    }

    #[test]
    fn every_image_that_can_be_embedded_is_and_one_undo_takes_it_back() {
        let (mut app, folder) = (drawing(), folder());
        let first = add(&mut app, image(&folder, "a.png", 0.0));
        let second = add(&mut app, image(&folder, "a.png", 10.0));
        let missing = add(&mut app, image(&folder, "no.png", 20.0));
        let unreadable = add(&mut app, image(&folder, "large.bmp", 30.0));
        let mut on_locked = image(&folder, "a.png", 40.0);
        on_locked.common_mut().layer = "KEPT".into();
        let locked = add(&mut app, on_locked);
        let scene = &mut app.tabs[0].scene;
        scene
            .session
            .document
            .layers
            .get_mut("KEPT")
            .unwrap()
            .lock();
        let inner = image(&folder, "a.png", 0.0);
        scene
            .define_block_from_owned_entities(vec![inner], "SIGN", glam::DVec3::ZERO)
            .unwrap();
        scene.set_current_layout("Layout1".into());
        let on_sheet = scene.add_entity(image(&folder, "a.png", 50.0));
        scene.set_current_layout("Model".into());
        let state = |app: &OpenCADStudio| {
            let document = &app.tabs[0].scene.session.document;
            let entities: Vec<EntityType> = document.entities().cloned().collect();
            (entities, document.objects.clone())
        };
        let before = state(&app);

        run(&mut app, "IMAGEBIND ALL YES");
        let said = said(&app);
        for (n, handle) in [first, second, on_sheet].into_iter().enumerate() {
            assert!(!attached(&app, handle), "{n}\n{said}");
        }
        for handle in [missing, unreadable, locked] {
            assert!(attached(&app, handle));
        }
        let EntityType::Ole2Frame(placed) = entity(&app, on_sheet) else {
            panic!("a frame on the sheet");
        };
        assert!(placed.is_paper_space);
        assert_eq!(placed.upper_left_corner, Vector3::new(50.0, 20.0, 0.0));
        assert_eq!(placed.lower_right_corner, Vector3::new(90.0, 0.0, 0.0));
        for line in [
            crate::tr!("image-bind", "embedded", count = "3", size = "0.1"),
            left_lines(&[(Left::Missing, "no.png".into())]).remove(0),
            left_lines(&[(Left::Unreadable, "large.bmp".into())]).remove(0),
            left_lines(&[(Left::Locked, "a.png".into())]).remove(0),
            left_lines(&[(Left::InBlock, "a.png".into())]).remove(0),
        ] {
            assert!(said.contains(&line), "{line} is not in\n{said}");
        }
        assert!(app.tabs[0].dirty && app.file_jobs.pending_image_reads == 0);

        let after = state(&app);
        let _ = app.update(Message::History(HistoryMsg::Undo));
        assert!(state(&app) == before);
        let _ = app.update(Message::History(HistoryMsg::Redo));
        assert!(state(&app) == after);
    }

    /// The objects of the model from the back to the front.
    fn draw_order(document: &document::Document) -> Vec<Handle> {
        let model = document.block_records.get("*Model_Space").unwrap();
        let sorted = document.objects.values().find_map(|object| match object {
            ObjectType::SortEntitiesTable(table) if table.block_owner_handle == model.handle => {
                Some(table)
            }
            _ => None,
        });
        let place = |handle: &Handle| match sorted {
            Some(table) => table.effective_sort_handle(*handle).value(),
            None => handle.value(),
        };
        let mut handles = model.entity_handles.clone();
        handles.sort_by_key(place);
        handles
    }

    /// Whoever opens the saved drawing finds the picture where the image was.
    #[test]
    fn the_saved_drawing_has_the_picture_in_the_place_of_the_image() {
        let (mut app, folder) = (drawing(), folder());
        let line = |x: f64| {
            let (low, high) = (Vector3::new(x, -5.0, 0.0), Vector3::new(x, 25.0, 0.0));
            EntityType::Line(document::entities::Line::from_points(low, high))
        };
        let first = add(&mut app, line(10.0));
        let mut plan = image(&folder, "a.png", 5.0);
        plan.common_mut().layer = "PLAN".into();
        let handle = add(&mut app, plan);
        let last = add(&mut app, line(20.0));
        app.tabs[0].scene.select_entity(first, true);
        run(&mut app, "DRAWORDER FRONT");
        let order = vec![handle, last, first];
        assert_eq!(draw_order(&app.tabs[0].scene.session.document), order);

        run(&mut app, "IMAGEBIND ALL YES");
        for name in ["plan.dwg", "plan.dxf"] {
            let path = folder.path().join(name);
            crate::io::save(&app.tabs[0].scene.session.document, &path).unwrap();
            let saved = crate::io::load_file(&path).unwrap();
            let Some(EntityType::Ole2Frame(picture)) = saved.get_entity(handle) else {
                panic!("no picture in {name}");
            };
            assert_eq!(
                picture.upper_left_corner,
                Vector3::new(5.0, 20.0, 0.0),
                "{name}"
            );
            assert_eq!(
                picture.lower_right_corner,
                Vector3::new(45.0, 0.0, 0.0),
                "{name}"
            );
            assert_eq!(picture.common.layer, "PLAN", "{name}");
            assert_eq!(draw_order(&saved), order, "{name}");
            let file = crate::io::ole_embed::embedded_picture(picture).expect("its file");
            assert_eq!(
                file.bytes,
                std::fs::read(folder.path().join("a.png")).unwrap()
            );
        }
    }

    #[test]
    fn only_the_selected_images_are_embedded() {
        let (mut app, folder) = (drawing(), folder());
        run(&mut app, "IMAGEBIND ALL");
        assert!(
            said(&app).contains(&crate::tr!("image-bind", "none")),
            "{}",
            said(&app)
        );
        let first = add(&mut app, image(&folder, "a.png", 0.0));
        let second = add(&mut app, image(&folder, "a.png", 10.0));
        run(&mut app, "IMAGEBIND");
        assert!(app.tabs[0].active_cmd.is_some(), "it asks for objects");
        let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
        app.tabs[0].scene.select_entity(second, true);
        run(&mut app, "IMAGEBIND");
        assert!(attached(&app, first) && !attached(&app, second));
        run(&mut app, "IMAGEBIND");
        assert!(said(&app).contains(&crate::tr!("image-bind", "none-selected")));
        run(&mut app, "IMAGEBIND EVERY");
        assert!(said(&app).contains(&crate::tr!("image-bind", "usage")));
        assert!(attached(&app, first));
    }

    /// The attached file may be gone later: the picture can be had back.
    #[test]
    fn an_embedded_picture_can_be_saved_as_a_file_again() {
        let (mut app, folder) = (drawing(), folder());
        let handle = add(&mut app, image(&folder, "a.png", 0.0));
        app.tabs[0].scene.select_entity(handle, true);
        assert!(offers(&mut app, "IMAGEBIND"));
        run(&mut app, "IMAGEBIND");
        assert!(!attached(&app, handle));
        app.tabs[0].scene.select_entity(handle, true);
        assert!(offers(&mut app, "OLEEXPORT"));
        let back = folder.path().join("back.png");
        run(&mut app, &format!("OLEEXPORT {}", back.display()));
        let bytes = |path: &std::path::Path| std::fs::read(path).unwrap();
        assert_eq!(bytes(&back), bytes(&folder.path().join("a.png")));
    }

    #[test]
    fn a_large_growth_is_asked_about() {
        let (mut app, folder) = (drawing(), folder());
        let small = add(&mut app, image(&folder, "a.png", 0.0));
        for x in [10.0, 20.0, 30.0] {
            add(&mut app, image(&folder, "large.bmp", x));
        }
        let question = crate::tr!("image-bind", "ask", count = "4", size = "62.7");
        for (answers, embedded) in [(&["N"][..], false), (&["LIMIT", "5", "300"], true)] {
            run(&mut app, "IMAGEBIND ALL");
            let command = app.tabs[0].active_cmd.as_ref().expect("a question");
            assert_eq!(command.prompt(), question);
            assert!(attached(&app, small));
            for text in answers {
                answer(&mut app, text);
            }
            assert!(app.tabs[0].active_cmd.is_none());
            assert_eq!(!attached(&app, small), embedded, "{}", said(&app));
        }
    }

    /// While the files are read the drawing stays usable: an image edited
    /// then stays, and a running command goes on to its end first.
    #[test]
    fn the_pictures_wait_for_a_running_command_and_skip_an_edited_image() {
        let (mut app, folder) = (drawing(), folder());
        let first = add(&mut app, image(&folder, "a.png", 0.0));
        let second = add(&mut app, image(&folder, "a.png", 10.0));
        let task = app.run_one_command_line("IMAGEBIND ALL");
        let read = OpenCADStudio::first_task_message(task);
        let EntityType::RasterImage(mut moved) = entity(&app, second) else {
            unreachable!();
        };
        moved.insertion_point.x += 1.0;
        assert!(app.tabs[0]
            .scene
            .update_entity(EntityType::RasterImage(moved)));
        run(&mut app, "LINE");
        let waiting = app.update(read);
        assert!(attached(&app, first) && app.tabs[0].active_cmd.is_some());
        assert_eq!(app.file_jobs.pending_image_reads, 1);
        let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
        app.drive_headless_task(waiting).unwrap();
        assert!(!attached(&app, first) && attached(&app, second));
        let changed = left_lines(&[(Left::Changed, "a.png".into())]).remove(0);
        assert!(said(&app).contains(&changed));
        assert_eq!(app.file_jobs.pending_image_reads, 0);
    }

    #[test]
    fn many_file_names_are_shortened() {
        let left: Vec<_> = (0..9)
            .map(|k| (Left::Missing, format!("{}.png", k % 7)))
            .collect();
        let line = left_lines(&left).remove(0);
        assert!(line.contains('9'), "{line}");
        assert!(
            line.contains("0.png, 1.png, 2.png, 3.png, 4.png, …"),
            "{line}"
        );
    }
}
