//! The Files page: where the application keeps its own files.

use super::*;

/// The folders of the application, those the user may move and the support
/// folders.
pub(super) fn folders<'a>(folders: &Folders) -> Section<'a> {
    // Support files take a list of folders, searched top to bottom: the
    // first row adds to it and empties it, each folder after it opens or
    // leaves the list.
    let mut add = row![].spacing(6);
    if !cfg!(target_arch = "wasm32") {
        add = add.push(row_button(
            crate::t!("Add..."),
            Some(Message::Options(OptionsMsg::ChooseFolder(MovableFolder::Support))),
        ));
        if !folders.support.is_empty() {
            add = add.push(row_button(
                crate::t!("Clear"),
                Some(Message::Options(OptionsMsg::FolderChosen(MovableFolder::Support, None))),
            ));
        }
    }
    let mut support = vec![Setting::new(crate::tr!("support-folder", "label"), add)
        .desc(crate::tr!("support-folder", "hint"))];
    for (index, path) in folders.support.iter().enumerate() {
        let mut buttons = row![row_button(
            crate::t!("Open folder"),
            Some(Message::FileOpen(FileOpenMsg::OpenFolder(path.clone()))),
        )]
        .spacing(6);
        if !cfg!(target_arch = "wasm32") {
            buttons = buttons.push(row_button(
                crate::t!("Remove"),
                Some(Message::Options(OptionsMsg::RemoveSupportFolder(index))),
            ));
        }
        support.push(Setting::new(format!("{}.", index + 1), buttons).desc(path.clone()));
    }
    Section::new(
        crate::t!("Files"),
        vec![
            folder_row(
                crate::t!("Configuration").into_owned(),
                folders.config.clone(),
                None,
            ),
            folder_row(
                crate::t!("Plot styles").into_owned(),
                folders.plot_styles.clone(),
                movable(MovableFolder::PlotStyles, folders.plot_styles_moved),
            ),
            folder_row(
                crate::t!("Plugins").into_owned(),
                folders.plugins.clone(),
                None,
            ),
            folder_row(
                crate::t!("Autosave files").into_owned(),
                folders.autosave.clone(),
                None,
            ),
            folder_row(
                crate::t!("Fonts").into_owned(),
                folders.fonts.clone(),
                movable(MovableFolder::Fonts, folders.fonts_moved),
            ),
        ]
        .into_iter()
        .chain(support)
        .chain([folder_row(
            crate::t!("Color book locations").into_owned(),
            folders.color_books.clone(),
            None,
        )])
        .collect(),
    )
    .restores(OptionsSection::Folders)
}

/// Where drawing templates are, and the one new drawings start from.
pub(super) fn templates<'a>(folders: &Folders, qnew_template: &'a str) -> Section<'a> {
    Section::new(
        crate::t!("Drawing templates"),
        vec![
            folder_row(
                crate::t!("Drawing templates").into_owned(),
                folders.templates.clone(),
                None,
            ),
            Setting::new(
                crate::t!("Default template for new drawings"),
                row![
                    text_input(crate::t!("Blank drawing").as_ref(), qnew_template).style(crate::ui::style::panel_look::input_style).size(13).padding([6, 10])
                        .on_input(|v0| Message::Options(OptionsMsg::QnewTemplateChanged(
                            v0
                        )))
                        .width(200),
                    row_button(
                        crate::t!("Browse..."),
                        Some(Message::Options(OptionsMsg::QnewTemplateBrowse)),
                    ),
                ]
                .spacing(6)
                .align_y(iced::Center),
            ),
        ],
    )
    .restores(OptionsSection::Templates)
}

/// A folder with the button that opens it and, for one that can move, the
/// buttons that choose another place.
fn folder_row<'a>(
    label: String,
    path: Option<String>,
    movable: Option<(MovableFolder, bool)>,
) -> Setting<'a> {
    let shown = path
        .clone()
        .unwrap_or_else(|| crate::t!("Not available").into_owned());
    let mut buttons = row![row_button(
        crate::t!("Open folder"),
        path.map(|path| Message::FileOpen(FileOpenMsg::OpenFolder(path))),
    )]
    .spacing(6);
    if let Some((folder, moved)) = movable {
        buttons = buttons.push(row_button(
            crate::t!("Change..."),
            Some(Message::Options(OptionsMsg::ChooseFolder(folder))),
        ));
        if moved {
            buttons = buttons.push(row_button(
                crate::t!("Default"),
                Some(Message::Options(OptionsMsg::FolderChosen(folder, None))),
            ));
        }
    }
    Setting::new(label, buttons).desc(shown)
}

/// Browsers have no folder picker.
fn movable(folder: MovableFolder, moved: bool) -> Option<(MovableFolder, bool)> {
    (!cfg!(target_arch = "wasm32")).then_some((folder, moved))
}
