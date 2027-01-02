//! The question, warning and recovery dialogs: titles, contents and the
//! windows they draw.

use super::{automatic_flow, dialog_button, sized_flow};
use crate::app::{Message, ModalKind as K, OpenCADStudio};
use crate::t;
use iced::widget::{button, column, container, row, text, Space};
use iced::{Background, Element, Fill, Fit, Theme};
use crate::ui::window::layers::LayerMsg;
use crate::ui::messages::SaveMsg;
use crate::ui::messages::BlockEditMsg;
#[cfg(target_arch = "wasm32")]
use crate::ui::messages::WebMsg;
#[cfg(not(target_arch = "wasm32"))]
use crate::ui::messages::ExternalChangeMsg;
use crate::ui::messages::SaveWarningMsg;
use crate::ui::messages::UnsavedDialogMsg;
use crate::ui::messages::FileAssociationMsg;
use crate::ui::window::about::AboutMsg;

#[cfg(test)]
#[path = "../conversion_loss_tests.rs"]
mod conversion_loss_tests;
#[cfg(test)]
#[path = "../ifccad_tests.rs"]
mod ifccad_tests;
#[cfg(test)]
#[path = "../unsaved_changes_tests.rs"]
mod unsaved_changes_tests;

impl OpenCADStudio {
    /// Title of the question, warning and recovery dialog `kind`.
    pub(super) fn prompt_dialog_title(&self, kind: K) -> String {
        match kind {
            K::PluginConsent => crate::t!("Approve Native Plugins").into_owned(),
            // Asked for with nothing newer out, it is the check's own window (#5391).
            K::UpdateNotice if self.lifecycle.update_notice_version.is_none() => {
                crate::tr!("modal", "check-for-updates")
            }
            K::UpdateNotice => crate::tr!("modal", "update-available"),
            K::AssocPrompt => crate::tr!("modal", "default-application"),
            K::DonationPrompt => crate::tr!("donation", "title"),
            K::GpuWarning => crate::tr!("gpu", "title"),
            K::AecDropWarning => crate::tr!("modal", "save-warning"),
            K::ConversionLoss => crate::tr!("modal", "save-warning"),
            K::IfccadAlphaWarning => crate::tr!("ifccad-ui", "alpha-title"),
            #[cfg(not(target_arch = "wasm32"))]
            K::FileInUse => crate::tr!("modal", "unable-save"),
            #[cfg(not(target_arch = "wasm32"))]
            K::ExternalChange => crate::tr!("modal", "drawing-changed"),
            K::LayerDeleteWarning => crate::tr!("modal", "delete-layer"),
            K::Unsaved => crate::tr!("modal", "unsaved-changes"),
            K::BlockEditChanges => crate::t!("Block - Save Parameter Changes?").into_owned(),
            K::SaveDialog => crate::tr!("modal", "save-drawing-as"),
            K::ServerPrompt => crate::t!("Files on a Server").into_owned(),
            K::MissingFonts => crate::t!("Missing fonts").into_owned(),
            K::CuiLisp => crate::tr!("cui", "lisp-ask-title"),
            K::Recovery => crate::tr!("modal", "recovery-report"),
            K::DrawingRecovery => crate::tr!("modal", "recovery-prompt"),
            K::RecoveryPrompt => crate::tr!("modal", "recovery-prompt"),
            #[cfg(target_arch = "wasm32")]
            K::AutosaveRestore => crate::t!("Recover Drawing").into_owned(),
            _ => String::new(),
        }
    }

    /// Content of the question, warning and recovery dialog `kind`, `None` when it has nothing to show.
    pub(super) fn prompt_dialog_content<'s>(
        &'s self,
        kind: K,
        ex: iced::Vector,
    ) -> Option<Element<'s, Message>> {
        Some(match kind {
            K::PluginConsent => sized_flow(ex, 640, 480, |flow| {
                crate::ui::window::plugin_manager::view_consent_modal(
                    &self.pending.pending_plugin_approvals,
                    flow,
                )
            }),
            K::UpdateNotice => self.update_notice_content(ex),
            K::AssocPrompt => automatic_flow(ex, default_assoc_dialog_window),
            K::DonationPrompt => {
                sized_flow(ex, 540, 360, donation_dialog_window)
            }
            K::GpuWarning => sized_flow(ex, 520, 400, |flow| {
                gpu_warning_window(&self.gpu.gpu_status, flow)
            }),
            K::AecDropWarning => self.aec_drop_content(ex),
            K::ConversionLoss => {
                let target = self
                    .pending.pending_conversion_save
                    .as_ref()
                    .map(crate::app::PendingConversionSave::format_name)
                    .unwrap_or_default();
                sized_flow(ex, 640, 480, |flow| {
                    conversion_loss_dialog_window(&self.save_warnings.conversion_losses, &target, flow)
                })
            }
            K::IfccadAlphaWarning => sized_flow(ex, 600, 480, |flow| {
                ifccad_alpha_dialog(&self.save_warnings.conversion_losses, flow)
            }),
            #[cfg(not(target_arch = "wasm32"))]
            K::FileInUse => {
                let (path, error, in_use) = self
                    .pending.pending_save_failure
                    .as_ref()
                    .map(|failure| (failure.path.display().to_string(), failure.error.clone(), failure.in_use))
                    .unwrap_or_default();
                automatic_flow(ex, |flow| save_failed_dialog_window(&path, &error, in_use, flow))
            }
            #[cfg(not(target_arch = "wasm32"))]
            K::ExternalChange => {
                let path = self
                    .pending.pending_external_change
                    .as_ref()
                    .map(|conflict| conflict.path.display().to_string())
                    .unwrap_or_default();
                automatic_flow(ex, |flow| external_change_dialog_window(&path, flow))
            }
            K::LayerDeleteWarning => {
                let (names, count) = self
                    .layer_manager.layer_delete_pending
                    .clone()
                    .unwrap_or_else(|| (Vec::new(), 0));
                automatic_flow(ex, |flow| layer_delete_warning_window(&names, count, flow))
            }
            K::Unsaved if self.quit_list_shown() => {
                let lines = self.quit_list_lines();
                let busy = self.pending.quit_list.applying;
                sized_flow(ex, 640, 720, |flow| {
                    crate::ui::window::close_drawings::view(&lines, busy, flow)
                })
            }
            K::Unsaved => self.unsaved_content(ex),
            K::BlockEditChanges => self.block_edit_changes_content(ex),
            K::SaveDialog => {
                crate::ui::modal::intrinsic_with_min(
                    save_as_dialog_window(&self.save_dialog, true),
                    save_as_dialog_window(&self.save_dialog, false),
                    iced::Size::new(414.0, 480.0),
                    ex,
                    // Allow the format and version menus to open inside the dialog.
                    iced::Size::new(414.0, 142.0),
                )
            }
            K::ServerPrompt => {
                let (subject, servers) = self.server_prompt.asked()?;
                let name = self.server_subject_name(subject)?;
                automatic_flow(ex, |_| {
                    crate::ui::window::server_prompt::view_window(&name, servers)
                })
            }
            K::CuiLisp => {
                let view = &self.cui_lisp.view;
                automatic_flow(ex, |_| {
                    crate::ui::window::cui_editor::lisp::consent_window(view)
                })
            }
            K::MissingFonts => {
                let fonts = self.missing_fonts_ui.missing_fonts.as_ref()?;
                let font_source = &self.missing_fonts_ui.font_source_input;
                automatic_flow(ex, |flow| {
                    crate::ui::window::missing_fonts::view_window(
                        fonts,
                        font_source,
                        self.missing_fonts_ui.missing_fonts_downloading,
                        self.missing_fonts_ui.missing_fonts_silence,
                        flow,
                    )
                })
            }
            K::Recovery => {
                let report = self.file_jobs.recovery_report.as_ref()?;
                sized_flow(ex, 680, 460, |flow| {
                    crate::ui::window::recovery::view_window(
                        report,
                        self.pending.pending_opens.is_empty(),
                        flow,
                    )
                })
            }
            K::DrawingRecovery => {
                let copies = &self.file_jobs.recovery_copies;
                let drawings = &self.file_jobs.recovery_drawings;
                sized_flow(ex, 640, 420, |flow| {
                    crate::ui::window::recovery::view_copies(copies, drawings, flow)
                })
            }
            K::RecoveryPrompt => {
                let opening = self.file_jobs.opening.as_ref()?;
                let error = opening.recovery_error.as_deref()?;
                automatic_flow(ex, |flow| {
                    crate::ui::window::recovery::view_prompt(&opening.name, error, flow)
                })
            }
            #[cfg(target_arch = "wasm32")]
            K::AutosaveRestore => {
                let name = self
                    .web.web_autosave_pending
                    .first()
                    .map(|entry| entry.name.clone())
                    .unwrap_or_default();
                let pending = self.web.web_autosave_pending.len();
                // What the crashed session had open, when it remembered.
                let session_drawings = self
                    .web.web_session
                    .as_ref()
                    .map(|session| session.tabs.len())
                    .filter(|count| *count > 0);
                automatic_flow(ex, |flow| {
                    autosave_restore_dialog_window(&name, pending, session_drawings, flow)
                })
            }
            _ => return None,
        })
    }

    /// Dialog content: a newer version, or that this one is current.
    fn update_notice_content<'s>(&'s self, ex: iced::Vector) -> Element<'s, Message> {
        let latest = self.lifecycle.update_notice_version.as_deref();
        let body = self.lifecycle.update_notice_body.as_deref().unwrap_or("");
        let (w, h) = if latest.is_some() { (560, 460) } else { (420, 220) };
        sized_flow(ex, w, h, |flow| {
            crate::ui::window::update_notice::view_window(
                latest,
                body,
                self.lifecycle.update_notice_asset.is_some()
                    && self.lifecycle.update_progress.is_none(),
                self.lifecycle.update_notice_wait,
                self.lifecycle.update_status.as_deref().map(|line| {
                    let percent = self.lifecycle.update_progress.as_ref();
                    (line, percent.map(|p| p.load(std::sync::atomic::Ordering::Relaxed) as u8))
                }),
                flow,
            )
        })
    }

    /// Dialog content: the edited block has unsaved parameter changes.
    fn block_edit_changes_content<'s>(&'s self, ex: iced::Vector) -> Element<'s, Message> {
        let pending = self.pending.pending_block_close.as_ref();
        let name = pending
            .and_then(|(id, _, _)| self.tabs.iter().find(|tab| tab.id == *id))
            .and_then(|tab| tab.active_block_edit_session())
            .map(|session| session.block_name.clone())
            .unwrap_or_default();
        let references = pending.map(|(_, _, references)| *references);
        automatic_flow(ex, |flow| {
            unsaved_changes_dialog_window(&name, flow, references)
        })
    }

    /// Dialog content: the save would drop AEC objects.
    fn aec_drop_content<'s>(&'s self, ex: iced::Vector) -> Element<'s, Message> {
        let src_label = self
            .tabs
            .get(self.active_tab)
            .map(|t| {
                let is_dxf = t
                    .current_path
                    .as_ref()
                    .and_then(|path| path.extension())
                    .and_then(|extension| extension.to_str())
                    .map(|extension| extension.eq_ignore_ascii_case("dxf"))
                    .unwrap_or(false);
                let version = if is_dxf {
                    t.scene.session.document.version
                } else {
                    t.scene
                        .session.document
                        .dwg_source_version
                        .unwrap_or(t.scene.session.document.version)
                };
                crate::io::format_for_version(version, is_dxf)
            })
            .unwrap_or_else(|| "DWG".to_string());
        // A set width: the message wraps at the same width when it
        // is measured and when it is drawn, so the buttons below it
        // are inside the window it opens (#4309).
        sized_flow_min(ex, 560.0, 400, |flow| {
            aec_drop_dialog_window(
                self.save_warnings.aec_drop_count,
                &self.save_dialog.save_dialog_format,
                &src_label,
                flow,
            )
        })
    }

    /// Dialog content: unsaved changes of the drawing being closed.
    fn unsaved_content<'s>(&'s self, ex: iced::Vector) -> Element<'s, Message> {
        let tab_name = match &self.pending.pending_close {
            Some(crate::app::PendingClose::Tab(tab_id)) => self
                .tabs
                .iter()
                .find(|t| t.id == *tab_id)
                .map(|t| t.tab_display_name())
                .unwrap_or_default(),
            Some(crate::app::PendingClose::Quit) => self
                .next_unsaved_at_quit()
                .map(|i| self.tabs[i].tab_display_name())
                .unwrap_or_default(),
            None => String::new(),
        };
        automatic_flow(ex, |flow| {
            unsaved_changes_dialog_window(&tab_name, flow, None)
        })
    }
}

/// [`sized_flow`] at a fixed `width` that is also its minimum: the dialog
/// never lays out narrower (capped by the window), so a footer row keeps
/// its width.
fn sized_flow_min<'a>(
    extra: iced::Vector,
    width: f32,
    max_height: u16,
    mut build: impl FnMut(crate::ui::modal::ModalSizing) -> Element<'a, Message>,
) -> Element<'a, Message> {
    crate::ui::modal::intrinsic_with_min(
        build(crate::ui::modal::ModalSizing::INTRINSIC),
        build(crate::ui::modal::ModalSizing::FILL),
        iced::Size::new(width, max_height as f32),
        extra,
        iced::Size::new(width, 0.0),
    )
}

fn dialog_body_style(theme: &Theme) -> container::Style {
    let palette = theme.palette();
    container::Style {
        background: Some(Background::Color(palette.background.base.color)),
        text_color: Some(palette.background.base.text),
        ..Default::default()
    }
}

fn dialog_muted_text_style(theme: &Theme) -> iced::widget::text::Style {
    iced::widget::text::Style {
        color: Some(crate::ui::style::readable::muted_text(theme)),
    }
}

fn save_disclosure(expanded: bool) -> Element<'static, Message> {
    use iced::widget::svg;
    // The chevron is centred geometrically, independent of the UI font baseline.
    let icon: &'static [u8] = if expanded {
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path d="M3 10.5 8 5.5 13 10.5" fill="none" stroke="white" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/></svg>"#
    } else {
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path d="M3 5.5 8 10.5 13 5.5" fill="none" stroke="white" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/></svg>"#
    };
    svg(svg::Handle::from_memory(icon)).width(16).height(16)
        .style(|theme: &Theme, _| svg::Style { color: Some(theme.palette().background.base.text) })
        .into()
}

/// The native picker owns the file name. Keep the footer out of both
/// scroll regions, including on screens smaller than the preferred size.
fn save_as_dialog_window(
    state: &crate::app::SaveDialogState,
    measuring: bool,
) -> Element<'_, Message> {
    use crate::ui::style::form::{dialog_button_styled_opt, labeled_pick_list};
    const IFCCAD_LABEL: &str = "IFCCAD (.ifccad)";
    let storage = state.ifccad_storage;
    let preview = &state.preview;
    let kind = match crate::io::parse_save_format(&state.save_dialog_format).0 {
        "ifccad" => IFCCAD_LABEL,
        "dxf" => "DXF",
        "dwt" => "DWT",
        _ => "DWG",
    };
    let year = &state.cad_version;
    let mut items: Vec<Element<'_, Message>> = Vec::new();
    #[cfg(target_arch = "wasm32")]
    {
        items.push(crate::ui::style::form::labeled_field(
            t!("File name:"), &state.save_dialog_filename,
            |name| Message::Save(SaveMsg::DialogFilenameChanged(name)), Fill,
        ));
        items.push(Space::new().height(8).into());
    }
    items.push(labeled_pick_list(
        t!("Format:"), vec!["DWG", "DXF", "DWT", IFCCAD_LABEL], Some(kind),
        move |name| Message::Save(SaveMsg::DialogFormatChanged(match name {
            IFCCAD_LABEL => "IFCCAD".to_owned(),
            "DWT" => "DWT 2018".to_owned(),
            _ => format!("{name} {year}"),
        })),
        Fill,
    ));
    if matches!(kind, "DWG" | "DXF") {
        items.push(Space::new().height(10).into());
        let versions: Vec<String> = crate::app::SaveDialogState::versions(kind)
            .map(str::to_owned).collect();
        // Keep four full rows in the client area on desktop. Use the same
        // pick list, line height and padding as the format selector.
        let line = iced::advanced::text::LineHeight::default().to_absolute(iced::Pixels(12.0));
        let list = crate::ui::dropdown_list::pick_list(Some(year.clone()), versions, |v: &String| v.clone())
            .on_select(move |v| Message::Save(SaveMsg::DialogFormatChanged(format!("{kind} {v}"))))
            .text_size(12)
            .padding([3, 6])
            .menu_height(4.0 * (line.0 + 6.0))
            .width(Fill);
        items.push(row![
            text(t!("Version")).size(11).width(crate::ui::style::form::LABEL_WIDTH)
                .style(dialog_muted_text_style),
            list,
        ].spacing(8).align_y(iced::Center).into());
    }
    if kind == IFCCAD_LABEL {
        push_ifccad_options(&mut items, storage);
    }
    push_save_preview(&mut items, preview);
    let actions = row![
        Space::new().width(Fill),
        dialog_button_styled_opt(
            t!("Save"),
            crate::ui::style::form::on_enter_maybe(
                (!preview.pending && preview.error.is_none())
                    .then_some(Message::Save(SaveMsg::DialogConfirm)),
            ),
            button::primary,
        ),
        dialog_button(t!("Cancel"), Message::Save(SaveMsg::DialogCancel), button::secondary),
    ].spacing(8);
    // Fractional line heights can round the viewport down by a physical pixel.
    // Leave slack in the measurement only, so a fitting form has no scrollbar.
    let body = column(items).width(Fill).padding(iced::Padding {
        right: 12.0, bottom: if measuring { 2.0 } else { 0.0 }, ..iced::Padding::ZERO
    });
    let height = if measuring { Fit } else { Fill };
    container(column![
        iced::widget::scrollable(body).width(Fill).height(height),
        actions,
    ].spacing(16).width(Fill).height(height))
        .style(dialog_body_style)
        .padding([18, 22]).width(Fill).height(height).into()
}

/// The encoding and compression of an IFCCAD save.
fn push_ifccad_options(items: &mut Vec<Element<'_, Message>>, storage: document::ifccad::IfccadStorage) {
    use crate::ui::style::form::{form_radio, LABEL_WIDTH};
    let binary = storage.encoding == document::ifccad::IfccadEncoding::Cbor;
    let change = |value| Message::Save(SaveMsg::DialogIfccadCbor(value));
    items.push(Space::new().height(12).into());
    items.push(
        row![
            text(crate::tr!("ifccad-ui", "encoding"))
                .size(11)
                .width(LABEL_WIDTH)
                .style(dialog_muted_text_style),
            Space::new().width(8),
            form_radio("CBOR", true, Some(binary), change),
            Space::new().width(19),
            form_radio("JSON", false, Some(binary), change),
        ]
        .align_y(iced::Center)
        .into(),
    );
    items.push(Space::new().height(11).into());
    items.push(
        row![
            Space::new().width(LABEL_WIDTH + 8.0),
            iced::widget::checkbox(storage.compressed)
                .label(crate::tr!("ifccad-ui", "compress"))
                .size(16)
                .spacing(6)
                .text_size(11)
                .on_toggle(|v| Message::Save(SaveMsg::DialogIfccadCompression(v))),
        ]
        .into(),
    );

    items.push(Space::new().height(12).into());
    items.push(row![
        crate::ui::icons::themed_primary(crate::ui::icons::INFO, 14.0),
        text(crate::tr!("ifccad-ui", "alpha-note"))
            .size(12).width(Fill).wrapping(iced::widget::text::Wrapping::WordOrGlyph)
    ].spacing(8).into());
}

/// What the save would lose, or why it cannot be saved this way.
fn push_save_preview<'a>(items: &mut Vec<Element<'a, Message>>, preview: &'a crate::app::SavePreview) {
    if preview.pending || preview.error.is_some() || !preview.losses.is_empty() {
        items.push(Space::new().height(14).into());
    }
    if let Some(error) = &preview.error {
        items.push(text(error.as_str()).size(12).style(|theme: &Theme| iced::widget::text::Style {
            color: Some(theme.palette().danger.base.color),
        }).wrapping(iced::widget::text::Wrapping::WordOrGlyph).into());
    } else if preview.pending {
        items.push(text(crate::tr!("ifccad-ui", "checking")).size(12)
            .style(dialog_muted_text_style).into());
    } else if !preview.losses.is_empty() {
        let count = preview.losses.len();
        let summary = column![
            text(crate::tr!("ifccad-ui", "warnings", count = count.to_string())).size(13)
                .style(|theme: &Theme| iced::widget::text::Style {
                    color: Some(theme.palette().warning.base.color),
                }),
            text(crate::tr!("ifccad-ui", "impact")).size(12),
        ].spacing(3).width(Fill);
        let toggle = button(row![
            crate::ui::icons::themed_warning(crate::ui::icons::WARNING, 16.0),
            summary,
            save_disclosure(preview.expanded),
        ].spacing(9).align_y(iced::Center))
            .padding([9, 12])
            .width(Fill)
            .style(|theme: &Theme, status| {
                let mut style = button::text(theme, status);
                let warn = theme.palette().warning.base.color;
                style.background = Some(Background::Color(warn.scale_alpha(
                    if matches!(status, button::Status::Hovered) { 0.16 } else { 0.07 },
                )));
                style.border = iced::Border {
                    color: warn.scale_alpha(0.65),
                    width: 1.0,
                    radius: 4.0.into(),
                };
                style.text_color = theme.palette().background.base.text;
                style
            })
            .on_press(Message::Save(SaveMsg::DialogToggleWarnings));
        items.push(toggle.into());
        if let Some(source) = &preview.source_format {
            items.push(button(text(format!("{} ({source})", t!("Save in source version"))).size(12))
                .style(button::text)
                .on_press(Message::Save(SaveMsg::DialogFormatChanged(source.clone()))).into());
        }
        if preview.expanded {
            let lines = column(preview.losses.iter().map(|message| {
                text(format!("• {message}")).size(12)
                    .wrapping(iced::widget::text::Wrapping::WordOrGlyph).into()
            })).spacing(7).padding(iced::Padding { right: 14.0, bottom: 3.0, ..iced::Padding::ZERO });
            items.push(Space::new().height(8).into());
            items.push(iced::widget::scrollable(lines).width(Fill).height(Fit.max(138)).into());
        }
    }
}

fn unsaved_changes_dialog_window(
    name: &str,
    sizing: crate::ui::modal::ModalSizing,
    block_references: Option<usize>,
) -> Element<'static, Message> {
    let block_edit = block_references.is_some();
    let prompt = if block_edit {
        column![
            text(t!(
                "Changes to parameters may update existing block references in ways that are not always obvious. What do you want to do?"
            ))
            .size(12)
            .style(dialog_muted_text_style),
            iced::widget::Space::new().height(4),
            text(crate::tf!(
                "Number of block references in the drawing: {}",
                block_references.unwrap_or(0)
            ))
            .size(12)
            .style(dialog_muted_text_style),
        ]
    } else {
        column![
            text(name.to_owned()).size(14),
            iced::widget::Space::new().height(4),
            text(crate::tr!("modal", "unsaved-save-prompt"))
                .size(12)
                .style(dialog_muted_text_style),
        ]
    };
    container(
        column![
            prompt,
            iced::widget::Space::new().height(20),
            row![
                dialog_button(
                    if block_edit {
                        t!("Save the changes")
                    } else {
                        format!("{} (S)", t!("Save")).into()
                    },
                    crate::ui::style::form::on_enter(if block_edit {
                        Message::BlockEdit(BlockEditMsg::ChangesSave)
                    } else {
                        Message::UnsavedDialog(UnsavedDialogMsg::Save)
                    }),
                    crate::ui::style::form::accent_button
                ),
                iced::widget::Space::new().width(8),
                dialog_button(
                    if block_edit {
                        t!("Discard the changes")
                    } else {
                        format!("{} (N)", t!("Don't Save")).into()
                    },
                    if block_edit {
                        Message::BlockEdit(BlockEditMsg::ChangesDiscard)
                    } else {
                        Message::UnsavedDialog(UnsavedDialogMsg::Discard)
                    },
                    crate::ui::style::form::neutral_button
                ),
                iced::widget::Space::new().width(8),
                dialog_button(
                    if block_edit {
                        t!("Cancel")
                    } else {
                        format!("{} (C)", t!("Cancel")).into()
                    },
                    if block_edit {
                        Message::BlockEdit(BlockEditMsg::ChangesCancel)
                    } else {
                        Message::UnsavedDialog(UnsavedDialogMsg::Cancel)
                    },
                    crate::ui::style::form::neutral_button
                ),
            ],
        ]
        .spacing(0),
    )
    .style(dialog_body_style)
    .center_x(sizing.width)
    .center_y(sizing.height)
    .padding([24, 28])
    .into()
}

/// Web crash-recovery prompt: an autosave snapshot of `name` is newer than
/// the drawing's last save. Restore opens it as a recovered tab; Discard
/// deletes the snapshot. With more than one snapshot still pending, "Restore
/// all" puts the whole remaining list through the same guarded open queue.
/// When the crashed session left a tab list behind, a muted line says how
/// much it had open. Mirrors the unsaved-changes dialog's layout.
#[cfg(target_arch = "wasm32")]
fn autosave_restore_dialog_window(
    name: &str,
    pending: usize,
    session_drawings: Option<usize>,
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'static, Message> {
    let mut body = column![text(crate::tf!(
        "\"{name}\" has an autosave copy newer than the last save."
    ))
    .size(14)]
    .spacing(0);
    if let Some(count) = session_drawings {
        body = body.push(iced::widget::Space::new().height(4)).push(
            text(crate::tf!(
                "Session had {count} open drawing(s).",
                count = count
            ))
            .size(12)
            .style(dialog_muted_text_style),
        );
    }
    body = body
        .push(iced::widget::Space::new().height(4))
        .push(
            text(t!("Restore it as a recovered tab, or discard the copy."))
                .size(12)
                .style(dialog_muted_text_style),
        )
        .push(iced::widget::Space::new().height(20));
    let mut buttons = row![dialog_button(
        t!("Restore"),
        crate::ui::style::form::on_enter(Message::Web(WebMsg::AutosaveRestore)),
        button::primary
    )];
    // Only worth its width once there is a batch to take in one click.
    if pending > 1 {
        buttons = buttons
            .push(iced::widget::Space::new().width(8))
            .push(dialog_button(
                t!("Restore all"),
                Message::Web(WebMsg::AutosaveRestoreAll),
                button::secondary,
            ));
    }
    buttons = buttons
        .push(iced::widget::Space::new().width(8))
        .push(dialog_button(
            t!("Discard"),
            Message::Web(WebMsg::AutosaveDiscard),
            button::danger,
        ));
    body = body.push(buttons);
    container(body)
        .style(dialog_body_style)
        .center_x(sizing.width)
        .center_y(sizing.height)
        .padding([24, 28])
        .into()
}

#[cfg(not(target_arch = "wasm32"))]
fn save_failed_dialog_window(
    path: &str,
    error: &str,
    in_use: bool,
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'static, Message> {
    let file_name = std::path::Path::new(path)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| t!("Drawing").into_owned());
    let heading = t!(
        "\"%{file_name}\" could not be saved.",
        file_name = file_name
    );
    let path_line = t!("Path: %{path}", path = path);
    let details = t!("Details: %{error}", error = error);
    let advice = if in_use {
        t!("The file is open or being used by another application. Close it there and retry, or save this drawing under a different name.").into_owned()
    } else {
        crate::tr!("modal", "save-failed-advice")
    };

    container(
        column![
            text(heading).size(14),
            Space::new().height(8),
            text(advice)
            .size(13)
            .width(Fit),
            Space::new().height(12),
            text(path_line).size(11).style(dialog_muted_text_style).width(Fit),
            Space::new().height(4),
            text(details).size(11).style(dialog_muted_text_style).width(Fit),
            Space::new().height(18),
            row![
                dialog_button(
                    t!("Retry"),
                    crate::ui::style::form::on_enter(Message::Save(SaveMsg::FileInUseRetry)),
                    button::primary
                ),
                Space::new().width(8),
                dialog_button(
                    t!("Save As"),
                    Message::Save(SaveMsg::FileInUseSaveAs),
                    button::secondary
                ),
                Space::new().width(8),
                dialog_button(
                    t!("Cancel"),
                    Message::Save(SaveMsg::FileInUseCancel),
                    button::secondary
                ),
            ],
        ]
        .spacing(0),
    )
    .style(dialog_body_style)
    .padding([18, 20])
    .width(sizing.width)
    .height(sizing.height)
    .into()
}

#[cfg(not(target_arch = "wasm32"))]
fn external_change_dialog_window(
    path: &str,
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'static, Message> {
    let file_name = std::path::Path::new(path)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| t!("Drawing").into_owned());
    let heading = t!(
        "\"%{file_name}\" was changed by another application.",
        file_name = file_name
    );
    let path_line = t!("Path: %{path}", path = path);

    container(
        column![
            text(heading).size(14),
            Space::new().height(8),
            text(t!(
                "Saving now could destroy those external changes. Reload the disk copy, save your local work elsewhere, or explicitly overwrite it."
            ))
            .size(13)
            .width(Fit),
            Space::new().height(12),
            text(path_line).size(11).style(dialog_muted_text_style).width(Fit),
            Space::new().height(18),
            row![
                dialog_button(
                    t!("Reload from Disk"),
                    Message::ExternalChange(ExternalChangeMsg::Reload),
                    button::primary
                ),
                Space::new().width(8),
                dialog_button(
                    t!("Save As"),
                    Message::ExternalChange(ExternalChangeMsg::SaveAs),
                    button::secondary
                ),
                Space::new().width(8),
                dialog_button(
                    t!("Overwrite"),
                    Message::ExternalChange(ExternalChangeMsg::Overwrite),
                    button::danger
                ),
                Space::new().width(8),
                dialog_button(
                    t!("Cancel"),
                    Message::ExternalChange(ExternalChangeMsg::Cancel),
                    button::secondary
                ),
            ],
        ]
        .spacing(0),
    )
    .style(dialog_body_style)
    .padding([18, 20])
    .width(sizing.width)
    .height(sizing.height)
    .into()
}

/// Warning shown before a lossy Save-As: the drawing carries unsupported
/// (AEC / application) objects that survive only as verbatim source-version
/// bytes, so saving to a different version or to DXF would drop them. Offers to
/// save in the source version (keep them) or proceed (drop them).
fn ifccad_alpha_dialog<'a>(
    losses: &'a [String],
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'a, Message> {
    let mut body = column![text(crate::tr!("ifccad-ui", "alpha-body"))
        .size(13)
        .wrapping(iced::widget::text::Wrapping::WordOrGlyph)]
    .spacing(8)
    .padding(iced::Padding {
        right: 14.0,
        bottom: 1.0,
        ..iced::Padding::ZERO
    });
    if !losses.is_empty() {
        body = body.push(text(crate::tr!("ifccad-ui", "conversion-title")).size(13));
        for line in
            ocs_save::grouped_save_warnings(losses.iter().map(|message| (None, message.as_str())))
        {
            body = body.push(
                text(format!("• {line}"))
                    .size(12)
                    .wrapping(iced::widget::text::Wrapping::WordOrGlyph),
            );
        }
    }
    container(
        column![
            iced::widget::scrollable(body)
                .width(sizing.width)
                .height(sizing.height),
            Space::new().height(16),
            row![
                dialog_button(
                    t!("Save"),
                    Message::SaveWarning(SaveWarningMsg::IfccadAlphaProceed),
                    button::warning
                ),
                Space::new().width(8),
                dialog_button(t!("Cancel"), Message::CloseModal, button::secondary),
            ],
        ]
        .width(sizing.width)
        .height(sizing.height),
    )
    .style(dialog_body_style)
    .padding([20, 24])
    .into()
}

fn conversion_loss_dialog_window<'a>(
    losses: &'a [String],
    target: &str,
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'a, Message> {
    let body_text = t!(
        "Saving as \"%{target}\" cannot keep the following, so it will be lost:",
        target = target,
    );
    // Leave room for the scrollbar and its rounded scroll offset at the end.
    let mut lines = column![].spacing(4).padding(iced::Padding {
        right: 14.0,
        bottom: 1.0,
        ..iced::Padding::ZERO
    });
    for line in
        ocs_save::grouped_save_warnings(losses.iter().map(|message| (None, message.as_str())))
    {
        lines = lines.push(
            text(format!("• {line}"))
                .size(12)
                .wrapping(iced::widget::text::Wrapping::WordOrGlyph),
        );
    }

    container(
        column![
            text(body_text).size(13),
            Space::new().height(8),
            iced::widget::scrollable(lines)
                .width(sizing.width)
                .height(sizing.height),
            iced::widget::Space::new().height(20),
            row![
                dialog_button(
                    t!("Save"),
                    Message::SaveWarning(SaveWarningMsg::ConversionLossProceed),
                    button::warning
                ),
                iced::widget::Space::new().width(8),
                dialog_button(t!("Back"), Message::SaveWarning(SaveWarningMsg::ConversionLossBack), button::secondary),
            ],
        ]
        .spacing(0)
        .width(sizing.width)
        .height(sizing.height),
    )
    .style(dialog_body_style)
    .center_x(sizing.width)
    .center_y(sizing.height)
    .padding([24, 28])
    .into()
}

fn aec_drop_dialog_window(
    count: usize,
    target: &str,
    src_version: &str,
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'static, Message> {
    let body_text = t!(
        "This drawing contains %{count} AEC/Civil objects that \"%{target}\" cannot store, so they will not be saved.\n\nTo keep them, save in the source version (%{src_version}).",
        count = count,
        target = target,
        src_version = src_version,
    );

    container(
        column![
            text(body_text).size(13),
            iced::widget::Space::new().height(20),
            row![
                dialog_button(
                    t!("Save in source version"),
                    crate::ui::style::form::on_enter(Message::SaveWarning(
                        SaveWarningMsg::AecDropSameVersion
                    )),
                    button::primary
                ),
                iced::widget::Space::new().width(8),
                dialog_button(t!("Save"), Message::SaveWarning(SaveWarningMsg::AecDropProceed), button::warning),
                iced::widget::Space::new().width(8),
                dialog_button(t!("Back"), Message::SaveWarning(SaveWarningMsg::AecDropBack), button::secondary),
            ],
        ]
        .spacing(0),
    )
    .style(dialog_body_style)
    .center_x(sizing.width)
    .center_y(sizing.height)
    .padding([24, 28])
    .into()
}

/// Confirmation shown when the chosen Save-As filename already exists in the
/// target folder. "Replace" overwrites; "Cancel" returns to the Save dialog.
/// Confirm deleting layer(s) that still have objects on them. "Delete Objects"
/// erases them and removes the layers; "Cancel" leaves everything.
fn layer_delete_warning_window(
    names: &[String],
    count: usize,
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'static, Message> {
    let obj = if count == 1 {
        t!("object")
    } else {
        t!("objects")
    };
    let has = if names.len() == 1 {
        t!("has")
    } else {
        t!("hold")
    };
    let those = if count == 1 {
        t!("that object")
    } else {
        t!("those objects")
    };
    let subject = if names.len() == 1 {
        t!("Layer \"%{name}\"", name = names[0]).into_owned()
    } else {
        t!("%{count} selected layers", count = names.len()).into_owned()
    };
    let body_text = t!(
        "%{subject} still %{has} %{count} %{obj}.\n\nDeleting will also remove %{those} from the drawing. Continue?",
        subject = subject,
        has = has,
        count = count,
        obj = obj,
        those = those,
    );

    container(
        column![
            text(body_text).size(13),
            iced::widget::Space::new().height(20),
            row![
                dialog_button(
                    t!("Delete Objects"),
                    Message::Layer(LayerMsg::DeleteConfirm),
                    button::danger
                ),
                iced::widget::Space::new().width(8),
                dialog_button(t!("Cancel"), Message::CloseModal, button::secondary),
            ],
        ]
        .spacing(0),
    )
    .style(dialog_body_style)
    .center_x(sizing.width)
    .center_y(sizing.height)
    .padding([24, 28])
    .into()
}

/// What the graphics verdict means and what usually fixes it. Two
/// situations share the dialog — a software rasterizer (slow, but drawing)
/// and no renderer at all (a blank viewport) — and the remedy hint is per
/// platform. "OK" closes it for this session; the status-bar pill brings it
/// back. "Don't show again" silences this verdict only, so a different
/// failure on the same machine still prompts.
fn gpu_warning_window(
    status: &crate::scene::pipeline::GpuStatus,
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'static, Message> {
    use crate::scene::pipeline::GpuStatus;
    let (headline, consequences) = match status {
        GpuStatus::Software(adapter) => (
            crate::tr!("gpu", "software-headline", adapter = adapter.name.clone()),
            Some(crate::tr!("gpu", "software-consequences")),
        ),
        _ => (crate::tr!("gpu", "no-renderer-headline"), None),
    };
    let mut body = column![text(headline).size(13)].spacing(8);
    if let Some(consequences) = consequences {
        body = body.push(text(consequences).size(13));
    }
    body = body.push(
        text(crate::app::startup::gpu_platform_hint())
            .size(13)
            .style(dialog_muted_text_style),
    );

    container(
        column![
            body,
            Space::new().height(20),
            row![
                dialog_button(
                    t!("OK"),
                    crate::ui::style::form::on_enter(Message::CloseModal),
                    button::primary
                ),
                Space::new().width(8),
                dialog_button(
                    crate::tr!("gpu", "silence"),
                    Message::About(AboutMsg::GpuWarningSilence),
                    button::secondary
                ),
            ],
        ]
        .spacing(0),
    )
    .style(dialog_body_style)
    .center_x(sizing.width)
    .center_y(sizing.height)
    .padding([24, 28])
    .into()
}

fn donation_dialog_window(sizing: crate::ui::modal::ModalSizing) -> Element<'static, Message> {
    container(
        column![
            text(crate::tr!("donation", "heading")).size(18),
            row![
                text(crate::tr!("donation", "body")).size(14).width(Fill),
                crate::ui::icons::themed(crate::ui::icons::HEART, 52.0),
            ]
            .spacing(20)
            .align_y(iced::Center),
            row![
                Space::new().width(Fill),
                dialog_button(
                    crate::tr!("start", "donate"),
                    Message::About(AboutMsg::DonationPromptDonate),
                    button::primary,
                ),
                dialog_button(
                    crate::tr!("donation", "decline"),
                    Message::CloseModal,
                    button::secondary,
                ),
            ]
            .spacing(8)
            .align_y(iced::Center),
        ]
        .spacing(18)
        .width(sizing.width),
    )
    .style(dialog_body_style)
    .padding([24, 28])
    .into()
}

/// One-time default application prompt.
fn default_assoc_dialog_window(sizing: crate::ui::modal::ModalSizing) -> Element<'static, Message> {
    container(
        column![
            text(t!("Make Open CAD Studio your default CAD app?"))
                .size(15),
            iced::widget::Space::new().height(10),
            text(t!("Open .dwg and .dxf drawings in Open CAD Studio by default. You can change this later in your system settings."))
                .size(12)
                .style(dialog_muted_text_style),
            iced::widget::Space::new().height(22),
            row![
                iced::widget::Space::new().width(Fit),
                dialog_button(t!("Not now"), Message::FileAssociation(FileAssociationMsg::No), button::secondary),
                iced::widget::Space::new().width(8),
                dialog_button(
                    t!("Yes, set as default"),
                    Message::FileAssociation(FileAssociationMsg::Yes),
                    button::primary
                ),
            ]
            .align_y(iced::Center),
        ]
        .spacing(0),
    )
    .style(dialog_body_style)
    .center_x(sizing.width)
    .center_y(sizing.height)
    .padding([24, 28])
    .into()
}
