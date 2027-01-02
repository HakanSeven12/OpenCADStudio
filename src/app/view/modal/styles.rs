//! The style manager and scale list dialogs: titles and contents.

use super::sized_flow;
use crate::app::{Message, ModalKind as K, OpenCADStudio};
use crate::t;
use iced::Element;

impl OpenCADStudio {
    /// Title of the style manager and scale list dialog `kind`.
    pub(super) fn style_dialog_title(&self, kind: K) -> String {
        match kind {
            K::StyleImport => t!("Import Styles").into_owned(),
            K::ArchStyles => t!("Style Manager").into_owned(),
            K::ScaleManager => crate::tr!("modal", "scale-manager"),
            K::AnnoObjectScale => crate::tr!("modal", "annotation-object-scale"),
            K::Plotstyle => crate::tr!("modal", "plot-style-editor"),
            K::TextStyle => crate::tr!("modal", "text-style-manager"),
            K::LinetypeManager => crate::tr!("modal", "linetype-manager"),
            K::MlStyle => crate::tr!("modal", "multiline-style-manager"),
            K::TableStyle => crate::tr!("modal", "table-style-manager"),
            K::MLeaderStyle => {
                crate::ui::style::mleaderstyle::title(&self.style_dialogs.mls, &self.style_dialogs.mleaderstyle_selected)
            }
            K::DimStyle => crate::ui::style::dimstyle::title(&self.style_dialogs.dsd),
            K::PointStyle => crate::tr!("modal", "point-style"),
            K::VisualStyles => crate::t!("Visual Styles Manager").into_owned(),
            _ => String::new(),
        }
    }

    /// Content of the style manager and scale list dialog `kind`, `None` when it has nothing to show.
    pub(super) fn style_dialog_content<'s>(
        &'s self,
        kind: K,
        ex: iced::Vector,
    ) -> Option<Element<'s, Message>> {
        Some(match kind {
            K::StyleImport => {
                let draft = self.style_manager.style_import.as_ref()?;
                sized_flow(ex, 540, 480, |flow| {
                    crate::ui::style::style_manager::import_view(
                        draft,
                        &self.tabs[self.active_tab].scene.session.document,
                        flow,
                    )
                })
            }
            K::ArchStyles => {
                let state = self.dialogs.arch_styles_dialog.as_ref()?;
                super::automatic_flow(ex, |flow| crate::ui::window::arch_styles::view_window(state, flow))
            }
            K::ScaleManager => self.scale_manager_content(ex),
            K::AnnoObjectScale => self.anno_object_scale_content(ex)?,
            K::Plotstyle => sized_flow(ex, 780, 540, |flow| {
                crate::ui::style::plotstyle::view_window(
                    &self.tabs[self.active_tab].scene.session.document,
                    self.plot_style_panel.active_plot_style.as_ref(),
                    self.plot_style_panel.plotstyle_panel_aci,
                    self.plot_style_panel.plotstyle_panel_named.as_deref(),
                    crate::ui::style::plotstyle::PlotStyleTyped {
                        new_name: &self.plot_style_panel.ps_new_style_buf,
                        color: &self.plot_style_panel.ps_color_buf,
                        lineweight: &self.plot_style_panel.ps_lineweight_buf,
                        screening: &self.plot_style_panel.ps_screening_buf,
                    },
                    flow,
                )
            }),
            K::TextStyle => self.text_style_content(ex),
            K::LinetypeManager => self.linetype_content(ex),
            K::MlStyle => self.mline_style_content(ex),
            K::TableStyle => self.table_style_content(ex),
            K::MLeaderStyle => self.mleader_style_content(ex),
            K::DimStyle => sized_flow(ex, 980, 660, |flow| {
                crate::ui::style::dimstyle::view_window(self.dim_style_view(), flow)
            }),
            K::PointStyle => sized_flow(ex, 360, 470, |flow| {
                crate::ui::style::point_style::view_window(
                    self.point_ui.point_mode_buf.unwrap_or_else(|| {
                        self.tabs[self.active_tab]
                            .scene
                            .session.document
                            .header
                            .point_display_mode
                    }),
                    self.point_ui.point_size_relative,
                    &self.point_ui.point_size_buf,
                    flow,
                )
            }),
            K::VisualStyles => {
                let tab = &self.tabs[self.active_tab];
                crate::ui::window::visual_styles::view_window(
                    crate::ui::window::visual_styles::View {
                        current: tab.render_mode,
                        crease: self.dialogs.visual_styles_crease.as_deref()?,
                        occluded: self.theme.model_space.occluded_edges,
                        silhouette: tab.scene.session.document.header.display_silhouette,
                    },
                )
            }
            _ => return None,
        })
    }

    /// Dialog content: Scale Manager.
    fn scale_manager_content<'s>(&'s self, ex: iced::Vector) -> Element<'s, Message> {
        let i = self.active_tab;
        let tab = &self.tabs[i];
        let scales: Vec<(String, String)> = tab
            .scene
            .scale_names_in_list_order()
            .into_iter()
            .map(|name| {
                let ratio = tab
                    .scene
                    .session.scale_paper_drawing(&name)
                    .map(|(p, d)| {
                        // Six decimals at most, trailing zeros dropped.
                        let short = |v: f64| {
                            let text = format!("{v:.6}");
                            text.trim_end_matches('0').trim_end_matches('.').to_string()
                        };
                        format!("{}:{}", short(p), short(d))
                    })
                    .unwrap_or_default();
                (name, ratio)
            })
            .collect();
        let current = tab.scene.session.document.header.current_annotation_scale.clone();
        let selected = &self.scale_list.scale_manager_selected;
        let at = scales
            .iter()
            .position(|(name, _)| name.eq_ignore_ascii_case(selected));
        let header = &tab.scene.session.document.header;
        let paper_unit: i16 = if matches!(header.insertion_units, 1..=3 | 8..=10 | 21..=24)
        {
            1
        } else {
            4
        };
        let units_of = |paper: f64, drawing: f64| {
            crate::ui::style::scale_manager::units_line(
                paper,
                drawing,
                paper_unit,
                header.insertion_units,
            )
        };
        // The picked rows still in the list.
        let picked: Vec<String> = self
            .scale_list.scale_manager_multi
            .iter()
            .filter(|name| scales.iter().any(|(n, _)| n.eq_ignore_ascii_case(name)))
            .cloned()
            .collect();
        let single = picked.len() == 1 && at.is_some();
        let units = if picked.len() > 1 {
            crate::t!("Varies: multiple scales selected.").into_owned()
        } else {
            tab.scene
                .session.scale_paper_drawing(selected)
                .map(|(paper, drawing)| units_of(paper, drawing))
                .unwrap_or_default()
        };
        let list = crate::ui::style::scale_manager::ListState {
            can_up: single && at.is_some_and(|at| at > 0),
            can_down: single && at.is_some_and(|at| at + 1 < scales.len()),
            can_edit: single,
            can_delete: picked.iter().any(|name| !self.anno_scale_referenced(i, name)),
            units,
            reset_asking: self.scale_list.scale_reset_asking,
            delete_asking: self.scale_list.scale_delete_asking,
        };
        let preview = {
            let paper = self.scale_list.scale_manager_paper_buf.trim().parse::<f64>().ok();
            let drawing = self.scale_list.scale_manager_drawing_buf.trim().parse::<f64>().ok();
            match (paper, drawing) {
                (Some(p), Some(d)) if p > 0.0 && d > 0.0 => units_of(p, d),
                _ => crate::t!("Paper and drawing units must be positive numbers.")
                    .into_owned(),
            }
        };
        let edit = self.scale_list.scale_rename.as_ref().map(|old| {
            crate::ui::style::scale_manager::EditCard {
                adding: self.scale_list.scale_edit_adding,
                name: &self.scale_list.scale_rename_buf,
                paper: &self.scale_list.scale_manager_paper_buf,
                drawing: &self.scale_list.scale_manager_drawing_buf,
                preview: preview.clone(),
                units_locked: !self.scale_list.scale_edit_adding && self.scale_units_locked(i, old),
                paper_unit,
                drawing_unit: header.insertion_units,
                error: self.scale_list.scale_edit_error.as_deref(),
            }
        });
        sized_flow(ex, 660, 400, |flow| {
            crate::ui::style::scale_manager::view_window(
                list.clone(),
                &scales,
                &picked,
                &current,
                edit.clone(),
                flow,
            )
        })
    }

    /// Dialog content: Annotation Object Scale.
    fn anno_object_scale_content<'s>(&'s self, ex: iced::Vector) -> Option<Element<'s, Message>> {
        let tab = &self.tabs[self.active_tab];
        let objects = self.anno_scale.anno_object_scale.staged.len();
        let label = self
            .anno_scale.anno_object_scale_target
            .and_then(|h| tab.scene.session.document.get_entity(h))
            .map(|e| match e {
                document::EntityType::Text(_) => "TEXT",
                document::EntityType::MText(_) => "MTEXT",
                document::EntityType::Insert(_) => "BLOCK",
                document::EntityType::MultiLeader(_) => "MULTILEADER",
                _ => "OBJECT",
            })
            .map(|label| if objects > 1 { "MULTIPLE" } else { label })
            .unwrap_or("—");
        let scales: Vec<(String, f64, f64)> = tab
            .scene
            .scale_names_in_list_order()
            .into_iter()
            .filter_map(|name| {
                let (paper, drawing) = tab.scene.session.scale_paper_drawing(&name)?;
                Some((name, paper, drawing))
            })
            .collect();
        Some(sized_flow(ex, 420, 420, |flow| {
            crate::ui::style::anno_object_scale::view_window(
                &self.anno_scale.anno_object_scale,
                label,
                &scales,
                flow,
            )
        }))
    }

    /// Dialog content: Text Style Manager.
    fn text_style_content<'s>(&'s self, ex: iced::Vector) -> Element<'s, Message> {
        let tab = &self.tabs[self.active_tab];
        let doc = &tab.scene.session.document;
        let styles: Vec<String> = self.style_names(crate::app::StyleKind::Text);
        let draft = &self.text_style_manager.textstyle_draft;
        let edited = draft.resolved();
        let textstyle_modified = self.textstyle_modified();
        let read_only = self.selected_textstyle_is_read_only();
        let pending = self.textstyle_pending_changes();
        let apply_summary = crate::ui::style::textstyle::ApplySummary {
            properties: pending.iter().map(|c| c.properties.len()).sum(),
            styles: pending
                .iter()
                .map(|change| {
                    (
                        change.name.clone(),
                        crate::app::text_style_users::summary_lines(change),
                    )
                })
                .collect(),
        };
        let ttf_flags = draft.style.true_type_font_flags;
        let (listed, rows) = self.textstyle_list();
        let preview = self.textstyle_preview(&edited);
        let usage =
            crate::app::text_style_users::usage_of(self.selected_textstyle_users());
        let (compare_opts, compare_name) =
            compare_choice(&styles, &self.text_style_manager.textstyle_selected, &self.text_style_manager.textstyle_compare);
        let mut comparison_sections = Vec::new();
        if let Some(b) = doc.text_styles.get(&compare_name) {
            let a = &edited;
            if (
                &a.font_file,
                &a.big_font_file,
                &a.true_type_font,
                a.is_shape_file,
            ) != (
                &b.font_file,
                &b.big_font_file,
                &b.true_type_font,
                b.is_shape_file,
            ) {
                comparison_sections.push(crate::i18n::translate("Fonts").into_owned());
            }
            if (a.height, a.width_factor, a.oblique_angle, a.last_height)
                != (b.height, b.width_factor, b.oblique_angle, b.last_height)
            {
                comparison_sections.push(crate::i18n::translate("Size").into_owned());
            }
            if (a.flags, a.is_vertical, a.annotative)
                != (b.flags, b.is_vertical, b.annotative)
            {
                comparison_sections.push(crate::i18n::translate("Effects").into_owned());
            }
        }
        sized_flow(ex, 960, 680, |flow| {
            crate::ui::style::textstyle::view_window(
                crate::ui::style::textstyle::TextStyleView {
                    styles: listed.clone(),
                    rows: rows.clone(),
                    in_use_only: self.text_style_manager.textstyle_in_use_only,
                    selected: &self.text_style_manager.textstyle_selected,
                    current: &tab.scene.session.document.header.current_text_style_name,
                    compare_name: compare_name.clone(),
                    compare_opts: compare_opts.clone(),
                    comparison_sections: comparison_sections.clone(),
                    read_only,
                    usage: usage.clone(),
                    usage_open: self.text_style_manager.textstyle_usage_open,
                    font_buf: &draft.style.font_file,
                    width_buf: &draft.width.text,
                    oblique_buf: &draft.oblique.text,
                    height_buf: &draft.height.text,
                    bigfont_buf: &draft.style.big_font_file,
                    ttf_buf: &draft.style.true_type_font,
                    width_error: draft.width.error(),
                    oblique_error: draft.oblique.error(),
                    height_error: draft.height.error(),
                    width_was: draft.width.was(),
                    oblique_was: draft.oblique.was(),
                    height_was: draft.height.was(),
                    invalid_fields: draft.invalid_fields(),
                    use_big_font: draft.big_font_on,
                    font_picker: &self.text_style_manager.textstyle_font_picker,
                    bigfont_picker: &self.text_style_manager.textstyle_bigfont_picker,
                    turned_off: draft.turned_off.clone(),
                    apply_summary: apply_summary.clone(),
                    preview: preview.clone(),
                    sample: &self.text_style_manager.textstyle_sample,
                    bold: ttf_flags & crate::entities::text_support::TTF_FLAG_BOLD != 0,
                    italic: ttf_flags & crate::entities::text_support::TTF_FLAG_ITALIC != 0,
                    backward: draft.style.flags.backward,
                    upside_down: draft.style.flags.upside_down,
                    vertical: draft.style.is_vertical,
                    annotative: draft.style.annotative,
                    orientation: draft.orientation,
                    modified: textstyle_modified,
                    rename_active: self.style_manager.style_rename.as_deref(),
                    rename_buf: &self.style_manager.style_rename_buf,
                    card: self.text_style_manager.textstyle_card.as_ref(),
                    context: self.text_style_manager.textstyle_context.as_deref(),
                },
                flow,
            )
        })
    }

    /// Dialog content: Linetype Manager.
    fn linetype_content<'s>(&'s self, ex: iced::Vector) -> Element<'s, Message> {
        let (styles, rows) = self.linetype_list();
        let current = {
            let name = &self.tabs[self.active_tab]
                .scene
                .session.document
                .header
                .current_linetype_name;
            if name.is_empty() {
                "ByLayer".to_string()
            } else {
                name.clone()
            }
        };
        let locked = self.linetype_is_locked(&self.linetype_manager.linetype_selected);
        let complex = self.linetype_is_complex();
        let preview = self.linetype_preview();
        let in_use =
            self.style_in_use(crate::app::StyleKind::Linetype, &self.linetype_manager.linetype_selected);
        let apply_blocked = self.linetype_draft_error();
        sized_flow(ex, 960, 680, |flow| {
            crate::ui::style::linetype::view_window(
                crate::ui::style::linetype::LinetypeView {
                    styles: styles.clone(),
                    rows: rows.clone(),
                    selected: &self.linetype_manager.linetype_selected,
                    current: current.clone(),
                    tab: self.linetype_manager.linetype_tab,
                    in_use_only: self.linetype_manager.linetype_in_use_only,
                    draft: &self.linetype_manager.linetype_draft,
                    editable: !locked && !complex,
                    complex,
                    locked,
                    in_use,
                    preview: preview.clone(),
                    apply_blocked: apply_blocked.clone(),
                    rename_active: self.style_manager.style_rename.as_deref(),
                    rename_buf: &self.style_manager.style_rename_buf,
                    library_status: &self.linetype_manager.linetype_library_status,
                },
                flow,
            )
        })
    }

    /// Dialog content: Multiline Style Manager.
    fn mline_style_content<'s>(&'s self, ex: iced::Vector) -> Element<'s, Message> {
        use document::objects::ObjectType;
        let tab = &self.tabs[self.active_tab];
        let styles = self.mline_style_list();
        let selected_style = tab.scene.session.document.objects.values().find_map(|o| match o {
            ObjectType::MLineStyle(s) if s.name == self.style_dialogs.mlstyle_selected => Some(s),
            _ => None,
        });
        let (compare_opts, compare_name) =
            compare_choice(&styles, &self.style_dialogs.mlstyle_selected, &self.style_dialogs.mlstyle_compare);
        let compare_style =
            tab.scene
                .session.document
                .objects
                .values()
                .find_map(|object| match object {
                    ObjectType::MLineStyle(style) if style.name == compare_name => {
                        Some(style)
                    }
                    _ => None,
                });
        let mut comparison_sections = Vec::new();
        if let (Some(a), Some(b)) = (selected_style, compare_style) {
            if (
                &a.description,
                a.flags,
                a.fill_color,
                a.start_angle,
                a.end_angle,
            ) != (
                &b.description,
                b.flags,
                b.fill_color,
                b.start_angle,
                b.end_angle,
            ) {
                comparison_sections
                    .push(crate::i18n::translate("Caps and Fill").into_owned());
            }
            if a.elements != b.elements {
                comparison_sections.push(crate::i18n::translate("Elements").into_owned());
            }
        }
        let in_use =
            self.style_in_use(crate::app::StyleKind::MLine, &self.style_dialogs.mlstyle_selected);
        sized_flow(ex, 960, 680, |flow| {
            crate::ui::style::mlstyle::view_window(
                crate::ui::style::mlstyle::MlStyleView {
                    styles: styles.clone(),
                    selected: &self.style_dialogs.mlstyle_selected,
                    style: selected_style,
                    current: tab.scene.session.document.header.multiline_style.clone(),
                    tab: self.style_dialogs.mlstyle_tab,
                    compare_name: compare_name.clone(),
                    compare_opts: compare_opts.clone(),
                    comparison_sections: comparison_sections.clone(),
                    in_use,
                    description: &self.mline_style_dialog.mln_description,
                    start_angle: &self.mline_style_dialog.mln_start_angle,
                    end_angle: &self.mline_style_dialog.mln_end_angle,
                    fill_color: &self.mline_style_dialog.mln_fill_color,
                    elements: &self.mline_style_dialog.mln_elements,
                    rename_active: self.style_manager.style_rename.as_deref(),
                    rename_buf: &self.style_manager.style_rename_buf,
                },
                flow,
            )
        })
    }

    /// Dialog content: Table Style Manager.
    fn table_style_content<'s>(&'s self, ex: iced::Vector) -> Element<'s, Message> {
        use document::objects::ObjectType;
        let tab = &self.tabs[self.active_tab];
        let styles = self.table_style_list();
        let selected_style = tab.scene.session.document.objects.values().find_map(|o| match o {
            ObjectType::TableStyle(s) if s.name == self.table_style_manager.tablestyle_selected => Some(s),
            _ => None,
        });
        let (compare_opts, compare_name) =
            compare_choice(&styles, &self.table_style_manager.tablestyle_selected, &self.table_style_manager.tablestyle_compare);
        let compare_style =
            tab.scene
                .session.document
                .objects
                .values()
                .find_map(|object| match object {
                    ObjectType::TableStyle(style) if style.name == compare_name => {
                        Some(style)
                    }
                    _ => None,
                });
        let comparison_sections = table_style_differences(selected_style.map(|b| &**b), compare_style.map(|b| &**b));
        let in_use =
            self.style_in_use(crate::app::StyleKind::Table, &self.table_style_manager.tablestyle_selected);
        let format_sample = self.table_style_format_sample(selected_style.map(|b| &**b), &tab.scene.session.document);
        let manage_in_use = self.table_style_dialog.ts_cards.manage.as_ref().is_some_and(|manage| {
            self.table_cell_style_in_use(self.active_tab, &manage.selected)
        });
        let cell_in_use = self.table_cell_style_in_use(self.active_tab, &self.table_style_dialog.ts_cell);
        let table_rows = table_style_rows(&tab.scene.session.document, &styles);
        sized_flow(ex, 1240, 760, |flow| {
            crate::ui::style::tablestyle::view_window(
                crate::ui::style::tablestyle::TableStyleView {
                    styles: styles.clone(),
                    selected: &self.table_style_manager.tablestyle_selected,
                    current: &tab.scene.session.document.header.current_table_style_name,
                    style: (selected_style).map(|b| &**b),
                    tab: self.table_style_manager.tablestyle_tab,
                    compare_name: compare_name.clone(),
                    compare_opts: compare_opts.clone(),
                    comparison_sections: comparison_sections.clone(),
                    in_use,
                    in_use_only: self.table_style_manager.tablestyle_in_use_only,
                    description: &self.table_style_dialog.ts_description,
                    cell: &self.table_style_dialog.ts_cell,
                    cell_height: &self.table_style_dialog.ts_cell_height,
                    cell_angle: &self.table_style_dialog.ts_cell_angle,
                    cell_hmargin: &self.table_style_dialog.ts_cell_hmargin,
                    cell_vmargin: &self.table_style_dialog.ts_cell_vmargin,
                    border: &self.table_style_dialog.ts_border,
                    cards: &self.table_style_dialog.ts_cards,
                    linetype_rows: table_style_linetype_rows(&tab.scene.session.document),
                    linetype_names: tab
                        .scene
                        .session.document
                        .line_types
                        .iter()
                        .map(|linetype| linetype.name.clone())
                        .collect(),
                    text_styles: tab
                        .scene
                        .session.document
                        .text_styles
                        .iter()
                        .filter(|style| !style.is_shape_file && !style.name.is_empty())
                        .map(|style| (style.name.clone(), style.handle))
                        .collect(),
                    linetypes: tab
                        .scene
                        .session.document
                        .line_types
                        .iter()
                        .map(|linetype| (linetype.name.clone(), linetype.handle))
                        .collect(),
                    template: selected_style
                        .and_then(|style| style.template())
                        .and_then(|handle| tab.scene.session.document.objects.get(&handle))
                        .and_then(|object| match object {
                            ObjectType::TableTemplate(table) => Some(&**table),
                            _ => None,
                        }),
                    rename_active: self.style_manager.style_rename.as_deref(),
                    rename_buf: &self.style_manager.style_rename_buf,
                    color_open: self.table_style_dialog.ts_color_open,
                    format_sample: format_sample.clone(),
                    manage_in_use,
                    cell_in_use,
                    rows: table_rows.clone(),
                },
                flow,
            )
        })
    }

    /// The edited cell style's data format with a sample.
    fn table_style_format_sample(
        &self,
        selected_style: Option<&document::objects::TableStyle>,
        doc: &document::Document,
    ) -> String {
        selected_style
            .and_then(|style| style.cell_style(&self.table_style_dialog.ts_cell))
            .map(|cell| {
                let format = &cell.cell_style.content_format;
                let state =
                    crate::app::update::table_style_cells::cell_format_state(format);
                format!(
                    "{} · {}",
                    crate::i18n::translate(crate::ui::window::table_cell_dialog::FORMAT_KINDS
                        [state.kind.min(8)]),
                    // General and Text have no format of their own:
                    // their sample as the type list shows it.
                    if matches!(state.kind, 4 | 7) {
                        crate::app::commands::table_cells::format_badges(
                            doc,
                            &state,
                        )[state.kind]
                            .clone()
                    } else {
                        crate::app::commands::table_cells::format_preview(
                            doc,
                            &state,
                        )
                    }
                )
            })
            .unwrap_or_default()
    }

    /// Dialog content: Multileader Style Manager.
    fn mleader_style_content<'s>(&'s self, ex: iced::Vector) -> Element<'s, Message> {
        use document::objects::ObjectType;
        let tab = &self.tabs[self.active_tab];
        let doc = &tab.scene.session.document;
        let (styles, in_use) = self.mleader_style_list();
        let style = doc.objects.values().find_map(|o| match o {
            ObjectType::MultiLeaderStyle(s) if s.name == self.style_dialogs.mleaderstyle_selected => {
                Some(s)
            }
            _ => None,
        });
        // ByLayer and ByBlock first, then the drawing's linetypes.
        let mut linetype_opts = vec!["ByLayer".to_string(), "ByBlock".to_string()];
        linetype_opts.extend(
            doc.line_types
                .iter()
                .map(|lt| lt.name.clone())
                .filter(|name| {
                    !name.eq_ignore_ascii_case("ByLayer")
                        && !name.eq_ignore_ascii_case("ByBlock")
                }),
        );
        let linetype_rows = || -> Vec<crate::ui::style::mleaderstyle::LinetypeRow> {
            linetype_opts
                .iter()
                .map(|name| {
                    let record = doc.line_types.get(name);
                    crate::ui::style::mleaderstyle::LinetypeRow {
                        name: name.clone(),
                        description: record
                            .map(|lt| lt.description.clone())
                            .unwrap_or_default(),
                        pattern: record
                            .map(|lt| lt.elements.iter().map(|e| e.length).collect())
                            .unwrap_or_default(),
                    }
                })
                .collect()
        };
        // A style without a linetype draws ByBlock.
        let line_type_name = style
            .and_then(|s| s.line_type_handle)
            .and_then(|h| doc.line_types.iter().find(|lt| lt.handle == h))
            .map(|lt| lt.name.clone())
            .unwrap_or_else(|| "ByBlock".to_string());
        let arrowhead_name = crate::entities::arrowheads::label(
            doc,
            style
                .and_then(|s| s.arrowhead_handle)
                .unwrap_or(document::types::Handle::NULL),
        );
        let arrow_opts =
            crate::entities::arrowheads::options(std::iter::once(arrowhead_name.as_str()));
        let mut textstyle_opts: Vec<String> = doc
            .text_styles
            .iter()
            .filter(|t| !t.is_shape_file && !t.name.is_empty())
            .map(|t| t.name.clone())
            .collect();
        textstyle_opts.sort_by_key(|name| name.to_lowercase());
        let text_style_name = style
            .and_then(|s| s.text_style_handle)
            .and_then(|h| doc.text_styles.iter().find(|t| t.handle == h))
            .map(|t| t.name.clone())
            .unwrap_or_else(|| "Standard".to_string());
        let block_name = crate::entities::leader_blocks::label(
            doc,
            style.and_then(|s| s.block_content_handle),
        );
        let mut block_opts: Vec<String> = crate::entities::leader_blocks::STANDARD
            .iter()
            .map(|(name, _)| name.to_string())
            .collect();
        if !block_opts.contains(&block_name) {
            block_opts.push(block_name.clone());
        }
        let user_blocks = crate::app::update::mleader_style::user_blocks(doc);
        sized_flow(ex, 880, 600, |flow| {
            crate::ui::style::mleaderstyle::view_window(
                crate::ui::style::mleaderstyle::View {
                    dialog: &self.style_dialogs.mls,
                    styles: styles.clone(),
                    in_use: in_use.clone(),
                    selected: &self.style_dialogs.mleaderstyle_selected,
                    current: &tab.active_mleader_style,
                    style: style.map(|b| &**b),
                    landing_distance: &self.mleader_style_dialog.mls_landing_distance,
                    landing_gap: &self.mleader_style_dialog.mls_landing_gap,
                    arrowhead_size: &self.mleader_style_dialog.mls_arrowhead_size,
                    text_height: &self.mleader_style_dialog.mls_text_height,
                    scale_factor: &self.mleader_style_dialog.mls_scale_factor,
                    break_gap: &self.mleader_style_dialog.mls_break_gap,
                    max_points: &self.mleader_style_dialog.mls_max_points,
                    default_text: &self.mleader_style_dialog.mls_default_text,
                    line_color: &self.mleader_style_dialog.mls_line_color,
                    text_color: &self.mleader_style_dialog.mls_text_color,
                    block_color: &self.mleader_style_dialog.mls_block_color,
                    block_scale: &self.mleader_style_dialog.mls_block_scale,
                    color_open: self.mleader_style_dialog.mls_color_open,
                    line_type_name: line_type_name.clone(),
                    linetype_opts: linetype_opts.clone(),
                    linetypes: linetype_rows(),
                    arrowhead_name: arrowhead_name.clone(),
                    arrow_opts: arrow_opts.clone(),
                    text_style_name: text_style_name.clone(),
                    textstyle_opts: textstyle_opts.clone(),
                    block_name: block_name.clone(),
                    block_opts: block_opts.clone(),
                    user_blocks: user_blocks.clone(),
                    unit: if doc.header.measurement == 1 { 4.0 } else { 0.18 },
                },
                flow,
            )
        })
    }
}

/// Select Linetype rows of the table style window: ByLayer, ByBlock and
/// the drawing's linetypes.
fn table_style_linetype_rows(
    doc: &document::Document,
) -> Vec<crate::ui::style::mleaderstyle::LinetypeRow> {
    use crate::ui::style::mleaderstyle::LinetypeRow;
    let mut rows: Vec<LinetypeRow> = ["ByLayer", "ByBlock"]
        .into_iter()
        .map(|name| LinetypeRow {
            name: name.into(),
            description: String::new(),
            pattern: Vec::new(),
        })
        .collect();
    rows.extend(
        doc.line_types
            .iter()
            .filter(|lt| {
                !lt.name.eq_ignore_ascii_case("ByLayer") && !lt.name.eq_ignore_ascii_case("ByBlock")
            })
            .map(|lt| LinetypeRow {
                name: lt.name.clone(),
                description: lt.description.clone(),
                pattern: lt.elements.iter().map(|e| e.length).collect(),
            }),
    );
    rows
}

/// The names other than `selected` that it can be compared with, and the one
/// picked: `wanted`, else the first.
fn compare_choice(styles: &[String], selected: &str, wanted: &str) -> (Vec<String>, String) {
    let compare_opts: Vec<String> = styles
        .iter()
        .filter(|name| !name.eq_ignore_ascii_case(selected))
        .cloned()
        .collect();
    let compare_name = compare_opts
        .iter()
        .find(|name| name.eq_ignore_ascii_case(wanted))
        .cloned()
        .or_else(|| compare_opts.first().cloned())
        .unwrap_or_default();
    (compare_opts, compare_name)
}

/// The sections of the table style window in which the two styles differ.
fn table_style_differences(
    selected: Option<&document::objects::TableStyle>,
    compared: Option<&document::objects::TableStyle>,
) -> Vec<String> {
    let mut comparison_sections = Vec::new();
    if let (Some(a), Some(b)) = (selected, compared) {
        if (
            &a.description,
            a.flow_direction,
            a.horizontal_margin,
            a.vertical_margin,
            a.title_suppressed,
            a.header_suppressed,
            a.annotative,
        ) != (
            &b.description,
            b.flow_direction,
            b.horizontal_margin,
            b.vertical_margin,
            b.title_suppressed,
            b.header_suppressed,
            b.annotative,
        ) {
            comparison_sections.push(crate::i18n::translate("General").into_owned());
        }
        if a.modern_overrides != b.modern_overrides
            || a.data_row_style != b.data_row_style
            || a.header_row_style != b.header_row_style
            || a.title_row_style != b.title_row_style
        {
            comparison_sections
                .push(crate::i18n::translate("Cell styles").into_owned());
        }
        if a.template().is_some() != b.template().is_some() {
            comparison_sections
                .push(crate::i18n::translate("Starting table").into_owned());
        }
    }
    comparison_sections
}

/// Each listed table style's table count.
fn table_style_rows(
    doc: &document::Document,
    styles: &[String],
) -> Vec<crate::ui::style::style_manager::StyleRow> {
    use document::objects::ObjectType;
    let handles: Vec<Option<document::Handle>> = styles
        .iter()
        .map(|name| {
            doc.objects.iter().find_map(|(handle, object)| match object {
                ObjectType::TableStyle(s) if s.name == *name => Some(*handle),
                _ => None,
            })
        })
        .collect();
    let mut counts = vec![0usize; styles.len()];
    for entity in doc.entities() {
        if let document::entities::EntityType::Table(table) = entity {
            if let Some(at) = handles
                .iter()
                .position(|handle| handle.is_some() && *handle == table.table_style_handle)
            {
                counts[at] += 1;
            }
        }
    }
    counts
        .into_iter()
        .map(|count| crate::ui::style::style_manager::StyleRow {
            count,
            ..Default::default()
        })
        .collect()
}
