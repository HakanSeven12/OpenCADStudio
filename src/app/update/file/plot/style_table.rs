//! Editing a plot style table in the plot style window.

use super::*;

impl OpenCADStudio {
    pub(in crate::app) fn commit_plotstyle_panel_baseline(&mut self) {
        if self.plot_style_panel.plotstyle_panel_baseline.is_some() {
            self.plot_style_panel.plotstyle_panel_baseline = Some(self.plot_style_panel.active_plot_style.clone());
        }
    }

    /// Up or Down in the Plot Style list: the color above or below, picked
    /// as a click picks it and kept in view. It stops at ACI 1 and ACI 255.
    pub(in crate::app) fn plotstyle_list_step(
        &mut self,
        direction: crate::ui::messages::ArrowKey,
    ) -> Task<Message> {
        // The list shows ACI 1 to 255: row 0 is ACI 1.
        const ROWS: usize = 255;
        if !self.plot_style_panel.plotstyle_keys_active {
            return Task::none();
        }
        let at = usize::from(self.plot_style_panel.plotstyle_panel_aci).checked_sub(1);
        let Some(row) = crate::ui::list_keys::step(at, ROWS, 1, direction) else {
            return Task::none();
        };
        let Ok(aci) = u8::try_from(row + 1) else {
            return Task::none();
        };
        let selected = self.update(Message::Plot(PlotMsg::StylePanelSelectAci(aci)));
        let Some(view) = self.plot_style_panel.plotstyle_list_view.as_mut() else {
            return selected;
        };
        let Some(offset) = view.offset_for_row(row, ROWS) else {
            return selected;
        };
        // Known at once, for the next key before the list reports back.
        view.offset = offset;
        Task::batch([
            selected,
            iced::widget::operation::scroll_to(
                crate::ui::style::plotstyle::aci_list_id(),
                iced::widget::scrollable::AbsoluteOffset { x: 0.0, y: offset },
            ),
        ])
    }

    pub(in crate::app) fn on_plot_style_panel_apply(&mut self) -> Task<Message> {
        let color_text = self.plot_style_panel.ps_color_buf.trim();
        let color = if color_text.is_empty() {
            None
        } else {
            let Some(hex) = color_text.strip_prefix('#').filter(|hex| hex.len() == 6) else {
                self.command_line.push_error(
                    crate::t!("Enter a plot color as #RRGGBB, or clear it to use object color.")
                        .as_ref(),
                );
                return Task::none();
            };
            let Ok(rgb) = u32::from_str_radix(hex, 16) else {
                self.command_line.push_error(
                    crate::t!("Enter a plot color as #RRGGBB, or clear it to use object color.")
                        .as_ref(),
                );
                return Task::none();
            };
            Some([
                ((rgb >> 16) & 0xFF) as u8,
                ((rgb >> 8) & 0xFF) as u8,
                (rgb & 0xFF) as u8,
            ])
        };

        let Ok(lineweight) = self.plot_style_panel.ps_lineweight_buf.trim().parse::<u8>() else {
            self.command_line
                .push_error(crate::t!("Choose a valid plot lineweight.").as_ref());
            return Task::none();
        };
        if lineweight != 255 && lineweight as usize > crate::io::plot_style::LW_TABLE.len() {
            self.command_line
                .push_error(crate::t!("Choose a valid plot lineweight.").as_ref());
            return Task::none();
        }

        // A whole number of percent; arithmetic works (`=100-35`).
        let screening =
            crate::entities::common::parse_typed_count(&self.plot_style_panel.ps_screening_buf)
                .and_then(|n| u8::try_from(n).ok());
        let Some(screening) = screening else {
            self.command_line
                .push_error(crate::t!("Screening must be a whole number from 0 to 100.").as_ref());
            return Task::none();
        };
        if screening > 100 {
            self.command_line
                .push_error(crate::t!("Screening must be a whole number from 0 to 100.").as_ref());
            return Task::none();
        }

        let aci = self.plot_style_panel.plotstyle_panel_aci as usize;
        if aci == 0 {
            self.command_line
                .push_error(crate::t!("Select a plot style color index from 1 to 255.").as_ref());
            return Task::none();
        }

        let created = self.plot_style_panel.active_plot_style.is_none();
        if let Some(entry) = self.selected_plot_style_entry_mut() {
            entry.color = color;
            entry.lineweight = lineweight;
            entry.screening = screening;
        }
        if created {
            self.command_line
                .push_output(crate::tf!("Created new CTB table, ACI {aci} updated.").as_ref());
        }
        Task::none()
    }

    /// The style the plot style editor shows, in a table it creates (an
    /// empty colour table) when none is loaded.
    fn selected_plot_style_entry_mut(
        &mut self,
    ) -> Option<&mut crate::io::plot_style::PlotStyleEntry> {
        let panel = &mut self.plot_style_panel;
        let table = panel.active_plot_style.get_or_insert_with(|| {
            crate::io::plot_style::PlotStyleTable::identity("Custom.ctb")
        });
        if table.is_stb {
            table.named_entries.get_mut(panel.plotstyle_panel_named.as_deref()?)
        } else {
            table.aci_entries.get_mut(panel.plotstyle_panel_aci as usize)
        }
    }

    /// Fill the editor's colour, lineweight and screening fields from the
    /// style it shows.
    pub(in crate::app) fn refresh_plot_style_buffers(&mut self) {
        let panel = &mut self.plot_style_panel;
        let entry = panel.active_plot_style.as_ref().and_then(|table| {
            if table.is_stb {
                table.named_entries.get(panel.plotstyle_panel_named.as_deref()?)
            } else {
                table.aci_entries.get(panel.plotstyle_panel_aci as usize)
            }
        });
        panel.ps_color_buf = entry
            .and_then(|e| e.color.map(|[r, g, b]| format!("#{r:02X}{g:02X}{b:02X}")))
            .unwrap_or_default();
        panel.ps_lineweight_buf = entry
            .map(|e| e.lineweight.to_string())
            .unwrap_or("255".into());
        panel.ps_screening_buf = entry
            .map(|e| e.screening.to_string())
            .unwrap_or("100".into());
    }

    /// A property of the shown style other than colour, lineweight and
    /// screening. A pen number that is not a number in range is not taken.
    pub(in crate::app) fn on_plot_style_entry_edit(
        &mut self,
        edit: crate::ui::style::plotstyle::PlotStyleEdit,
    ) -> Task<Message> {
        use crate::ui::style::plotstyle::PlotStyleEdit as E;
        let pen = |text: &str, max: u16| -> Option<u16> {
            let text = text.trim();
            if text.is_empty() {
                return Some(0);
            }
            text.parse::<u16>().ok().filter(|n| *n <= max)
        };
        let Some(entry) = self.selected_plot_style_entry_mut() else {
            return Task::none();
        };
        match edit {
            E::Description(text) => entry.description = text,
            E::Dither(on) => entry.color_policy = (entry.color_policy & !1) | u8::from(on),
            E::Grayscale(on) => {
                entry.color_policy = (entry.color_policy & !2) | (u8::from(on) << 1)
            }
            E::Pen(text) => {
                if let Some(n) = pen(&text, 32) {
                    entry.physical_pen_number = n;
                }
            }
            E::VirtualPen(text) => {
                if let Some(n) = pen(&text, 255) {
                    entry.virtual_pen_number = n;
                }
            }
            E::Linetype(n) => entry.linetype = n,
            E::Adaptive(on) => entry.adaptive_linetype = on,
            E::EndStyle(n) => entry.end_style = n,
            E::JoinStyle(n) => entry.join_style = n,
            E::FillStyle(n) => entry.fill_style = n,
        }
        Task::none()
    }

    /// Add a style to a named table: a copy of Normal under the typed name.
    pub(in crate::app) fn on_plot_style_add_named(&mut self) -> Task<Message> {
        let name = self.plot_style_panel.ps_new_style_buf.trim().to_string();
        let Some(table) = self.plot_style_panel.active_plot_style.as_mut() else {
            return Task::none();
        };
        if !table.is_stb
            || name.is_empty()
            || table.named_entries.keys().any(|n| n.eq_ignore_ascii_case(&name))
        {
            return Task::none();
        }
        let mut entry = table.named_entries.get("Normal").cloned().unwrap_or_default();
        entry.name = name.clone();
        entry.localized_name = name.clone();
        entry.description.clear();
        let mut table = rewritten_plot_style_table(table);
        table.named_entries.insert(name.clone(), entry);
        self.plot_style_panel.active_plot_style = Some(table);
        self.plot_style_panel.ps_new_style_buf.clear();
        self.plot_style_panel.plotstyle_panel_named = Some(name);
        self.refresh_plot_style_buffers();
        Task::none()
    }

    /// Delete the shown style of a named table; Normal stays.
    pub(in crate::app) fn on_plot_style_delete_named(&mut self) -> Task<Message> {
        let Some(name) = self.plot_style_panel.plotstyle_panel_named.clone() else {
            return Task::none();
        };
        let Some(table) = self.plot_style_panel.active_plot_style.as_ref() else {
            return Task::none();
        };
        if !table.is_stb || name == "Normal" || !table.named_entries.contains_key(&name) {
            return Task::none();
        }
        let mut table = rewritten_plot_style_table(table);
        table.named_entries.remove(&name);
        self.plot_style_panel.active_plot_style = Some(table);
        self.plot_style_panel.plotstyle_panel_named = Some("Normal".into());
        self.refresh_plot_style_buffers();
        Task::none()
    }

    pub(in crate::app) fn on_plot_style_panel_save(&mut self) -> Task<Message> {
        if self.plot_style_panel.active_plot_style.is_none() {
            self.command_line.push_error(
                crate::t!("No plot style table loaded. Load or create one first.").as_ref(),
            );
            return Task::none();
        }
        let default_name = self
            .plot_style_panel.active_plot_style
            .as_ref()
            .map(|t| t.name.clone())
            .unwrap_or("export.ctb".into());
        let extension = if default_name.to_ascii_lowercase().ends_with(".stb") {
            ["stb", "STB"]
        } else {
            ["ctb", "CTB"]
        };
        Task::perform(
            async move {
                let dialog = crate::sys::file_dialog()
                    .set_title(crate::t!("Save Plot Style Table").as_ref())
                    .set_file_name(&default_name)
                    .add_filter(crate::t!("Plot Style Files").as_ref(), &extension)
                    .add_filter(crate::t!("All Files").as_ref(), &["*"]);
                #[cfg(not(target_arch = "wasm32"))]
                let dialog = match crate::io::plot_style::ensure_plot_styles_dir() {
                    Ok(dir) => dialog.set_directory(dir),
                    Err(_) => dialog,
                };
                dialog
                    .save_file()
                    .await
                    .map(|h| crate::sys::handle_path(&h))
            },
            |v0| Message::Plot(PlotMsg::StylePanelSavePath(v0)),
        )
    }
}
