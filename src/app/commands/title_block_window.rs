//! The title block windows: opens them, reads the files they ask for and
//! carries out what they request (TITLEBLOCK, TITLEBLOCKPLACE and
//! TITLEBLOCKMANAGE).

use std::path::PathBuf;

use iced::Task;

use super::title_block::{drawing, library_files, Done};
use crate::app::{Message, ModalKind, OpenCADStudio};
use crate::ui::window::title_block::place::{self, Choice, TitlePlaceMsg};
use crate::ui::window::title_block::sheets::{self, TitleSheetsMsg};
use crate::ui::window::title_block::wizard::{self, Start, TitleBlockMsg};
use crate::ui::window::title_block::Drawing;
use crate::{t, tf};

/// A window and the drawing it is for.
pub(crate) struct TitleDialog<S> {
    pub(crate) state: S,
    tab: u64,
}

impl OpenCADStudio {
    /// The folder of the library: the one the Blocks palette shows, or the
    /// one it had last.
    fn title_library(&self) -> Option<PathBuf> {
        let palette = &self.block_dialogs.block_palette;
        palette
            .library_dir
            .iter()
            .cloned()
            .chain(palette.libraries.iter().map(PathBuf::from))
            .find(|folder| folder.is_dir())
    }

    fn title_drawing(&self, i: usize) -> Drawing {
        let library = self.title_library();
        Drawing {
            files: library.as_deref().map_or(Vec::new(), library_files),
            library,
            ..drawing(&self.tabs[i].scene)
        }
    }

    fn show_title_window(&mut self, kind: ModalKind) {
        self.ribbon.close_dropdown();
        self.reset_modal_geometry();
        self.active_modal = Some(kind);
    }

    fn open_title_wizard(&mut self, i: usize, change: Option<&str>) {
        let drawing = self.title_drawing(i);
        let state = match change {
            Some(name) => wizard::State::change(drawing, name),
            None => wizard::State::new(drawing),
        };
        let tab = self.tabs[i].id;
        self.dialogs.title_block = Some(TitleDialog { state, tab });
        self.show_title_window(ModalKind::TitleBlock);
    }

    fn open_title_place(&mut self, i: usize, block: Option<&str>) {
        let current = self.tabs[i].scene.session.current_layout.clone();
        let state = place::State::new(self.title_drawing(i), block, &current);
        let tab = self.tabs[i].id;
        self.dialogs.title_place = Some(TitleDialog { state, tab });
        self.show_title_window(ModalKind::TitlePlace);
    }

    fn open_title_sheets(&mut self, i: usize) {
        // A field shows an old value until something updates it.
        self.tabs[i].scene.refresh_all_title_fields();
        let state = sheets::State::new(self.title_drawing(i));
        let tab = self.tabs[i].id;
        self.dialogs.title_sheets = Some(TitleDialog { state, tab });
        self.show_title_window(ModalKind::TitleSheets);
    }

    fn say_title_lines(&mut self, lines: &[String]) {
        for line in lines {
            self.command_line.push_info(line);
        }
    }

    /// Lists the library again in the Blocks palette after a new file.
    fn title_file_written(&mut self, done: &Done) -> Task<Message> {
        match &done.written {
            Some(path) => self.relist_block_library(path),
            None => Task::none(),
        }
    }

    /// Reads title block `name` of the library.
    fn read_title_file(
        &self,
        name: String,
        send: fn(String, Result<Box<crate::ui::window::title_block::Block>, String>) -> Message,
    ) -> Task<Message> {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(folder) = self.title_library() {
            let file = name.clone();
            return crate::app::update::background_task(
                t!("Libraries"),
                move || super::title_block::read_library(&folder, &file).map(Box::new),
                move |result| send(name, result),
            );
        }
        let _ = (name, send);
        Task::none()
    }

    pub(in crate::app) fn on_title_block(&mut self, message: TitleBlockMsg) -> Task<Message> {
        let i = self.active_tab;
        let tab = self.tabs[i].id;
        let own = |dialog: &&mut TitleDialog<wizard::State>| dialog.tab == tab;
        let Some(dialog) = self.dialogs.title_block.as_mut().filter(own) else {
            return Task::none();
        };
        match message {
            TitleBlockMsg::Start(Start::Library(name)) => {
                dialog
                    .state
                    .edit(TitleBlockMsg::Start(Start::Library(name.clone())));
                self.read_title_file(name, |name, result| {
                    Message::TitleBlock(TitleBlockMsg::Loaded(name, result))
                })
            }
            TitleBlockMsg::PickLogo => pick_logo(),
            TitleBlockMsg::PickFolder => pick_folder(),
            TitleBlockMsg::FolderPicked(Some(folder)) => {
                let files = library_files(&folder);
                dialog.state.set_library(Some(folder.clone()), files);
                self.open_block_library(folder)
            }
            TitleBlockMsg::Finish => {
                let Ok(request) = dialog.state.request() else {
                    return Task::none();
                };
                let place = dialog.state.wants_place();
                match self.title_block_build(i, &request) {
                    Ok(done) => {
                        self.close_active_modal();
                        self.say_title_lines(&done.lines);
                        if place {
                            self.open_title_place(i, Some(&request.name));
                        }
                        self.title_file_written(&done)
                    }
                    Err(error) => {
                        if let Some(dialog) = self.dialogs.title_block.as_mut() {
                            dialog.state.error = Some(error);
                        }
                        Task::none()
                    }
                }
            }
            field => {
                dialog.state.edit(field);
                Task::none()
            }
        }
    }

    pub(in crate::app) fn on_title_place(&mut self, message: TitlePlaceMsg) -> Task<Message> {
        let i = self.active_tab;
        let tab = self.tabs[i].id;
        let own = |dialog: &&mut TitleDialog<place::State>| dialog.tab == tab;
        let Some(dialog) = self.dialogs.title_place.as_mut().filter(own) else {
            return Task::none();
        };
        match message {
            TitlePlaceMsg::Choose(Choice::Library(name)) => {
                let choice = Choice::Library(name.clone());
                dialog.state.edit(TitlePlaceMsg::Choose(choice));
                self.read_title_file(name, |name, result| {
                    Message::TitlePlace(TitlePlaceMsg::Loaded(name, result))
                })
            }
            TitlePlaceMsg::Apply => {
                let Ok(request) = dialog.state.request() else {
                    return Task::none();
                };
                match self.title_block_place(i, &request) {
                    Ok(done) => {
                        self.close_active_modal();
                        self.say_title_lines(&done.lines);
                        self.finish_pending_history(i);
                        self.on_layout_switch(request.layout)
                    }
                    Err(error) => {
                        if let Some(dialog) = self.dialogs.title_place.as_mut() {
                            dialog.state.error = Some(error);
                        }
                        Task::none()
                    }
                }
            }
            field => {
                dialog.state.edit(field);
                Task::none()
            }
        }
    }

    pub(in crate::app) fn on_title_sheets(&mut self, message: TitleSheetsMsg) -> Task<Message> {
        let i = self.active_tab;
        let tab = self.tabs[i].id;
        let own = |dialog: &&mut TitleDialog<sheets::State>| dialog.tab == tab;
        let Some(dialog) = self.dialogs.title_sheets.as_mut().filter(own) else {
            return Task::none();
        };
        let saves = matches!(message, TitleSheetsMsg::Save);
        let revises = matches!(message, TitleSheetsMsg::AddRevision);
        let result = match message {
            TitleSheetsMsg::Save => {
                let request = dialog.state.values_request();
                self.title_block_values(i, &request)
                    .map(|lines| (t!("The values are saved.").into_owned(), lines))
            }
            TitleSheetsMsg::AddRevision => {
                let (inserts, revision) = (dialog.state.revised(), dialog.state.revision.clone());
                self.title_block_revise(i, &inserts, &revision)
                    .map(|lines| {
                        let words = tf!("Revision added. Sheets: {}", inserts.len());
                        (words.into_owned(), lines)
                    })
            }
            TitleSheetsMsg::CorrectScales => self.title_block_scales(i).map(|count| {
                let words = tf!("Corrected scales: {}", count);
                (words.into_owned(), Vec::new())
            }),
            // The wizard takes the place of this window.
            TitleSheetsMsg::Edit(_) if dialog.state.unsaved() => {
                let words = t!("Save the values first.").into_owned();
                dialog.state.notice = Some(Err(words));
                return Task::none();
            }
            TitleSheetsMsg::Edit(name) => {
                self.close_active_modal();
                self.open_title_wizard(i, Some(&name));
                return Task::none();
            }
            field => {
                dialog.state.edit(field);
                return Task::none();
            }
        };
        self.finish_pending_history(i);
        let drawing = self.title_drawing(i);
        let Some(dialog) = self.dialogs.title_sheets.as_mut() else {
            return Task::none();
        };
        if result.is_ok() {
            dialog.state.set_drawing(drawing);
            if saves {
                dialog.state.saved();
            }
            if revises {
                // A second click must not add it again.
                dialog.state.revision = Default::default();
            }
        }
        dialog.state.notice = Some(result.map(|(words, lines)| {
            let all: Vec<String> = std::iter::once(words).chain(lines).collect();
            all.join(" ")
        }));
        Task::none()
    }
}

/// Asks for a logo file and reads it.
fn pick_logo() -> Task<Message> {
    let read = |result| Message::TitleBlock(TitleBlockMsg::LogoRead(result));
    let dialog = crate::sys::file_dialog()
        .set_title(t!("Choose a logo").as_ref())
        .add_filter(
            t!("Pictures").as_ref(),
            &["svg", "png", "jpg", "jpeg", "SVG", "PNG", "JPG", "JPEG"],
        );
    #[cfg(not(target_arch = "wasm32"))]
    let work = async move {
        let path = crate::sys::handle_path(&dialog.pick_file().await?);
        let (tx, rx) = iced::futures::channel::oneshot::channel();
        // A large SVG takes a moment to draw.
        std::thread::spawn(move || {
            let _ = tx.send(crate::io::title_block_logo::read(&path).map(Box::new));
        });
        rx.await.ok()
    };
    #[cfg(target_arch = "wasm32")]
    let work = async move {
        let handle = dialog.pick_file().await?;
        let bytes = handle.read().await;
        let name = handle.file_name();
        Some(crate::io::title_block_logo::from_bytes(&name, bytes).map(Box::new))
    };
    Task::perform(work, read)
}

#[cfg(not(target_arch = "wasm32"))]
fn pick_folder() -> Task<Message> {
    let title = t!("Choose the library folder").into_owned();
    Task::perform(
        async move {
            crate::sys::file_dialog()
                .set_title(&title)
                .pick_folder()
                .await
                .map(|handle| crate::sys::handle_path(&handle))
        },
        |folder| Message::TitleBlock(TitleBlockMsg::FolderPicked(folder)),
    )
}

#[cfg(target_arch = "wasm32")]
fn pick_folder() -> Task<Message> {
    Task::none()
}

fn blocked(app: &mut OpenCADStudio, i: usize) -> bool {
    let barrier = app.tabs[i].scene.title_block_barrier();
    if let Some(error) = &barrier {
        app.command_line.push_error(error);
    }
    barrier.is_some()
}

fn open_wizard(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    if !blocked(app, i) {
        app.open_title_wizard(i, None);
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["TITLEBLOCK"],
    open_wizard
));

fn open_place(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    if !blocked(app, i) {
        app.open_title_place(i, None);
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["TITLEBLOCKPLACE"],
    open_place
));

fn open_sheets(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    if !blocked(app, i) {
        app.open_title_sheets(i);
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["TITLEBLOCKMANAGE"],
    open_sheets
));

#[cfg(test)]
#[path = "title_block_window_tests.rs"]
mod tests;
