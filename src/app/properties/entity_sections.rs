//! The sections the Properties panel shows for one object.

use super::*;
use crate::scene::model::object::PropSection;
use document::entities::table::{CellEdgeFlags, CellStylePropertyFlags, CellValueType};

/// The table cell the panel shows, with what its row and table give it.
struct CellShown<'a> {
    table: &'a document::entities::Table,
    row: &'a document::entities::table::TableRow,
    cell: &'a document::entities::table::TableCell,
    row_index: usize,
    column_index: usize,
    title_suppressed: bool,
    header_suppressed: bool,
    horizontal_margin: f64,
    vertical_margin: f64,
    style: Option<&'a document::objects::TableStyle>,
}

impl<'a> CellShown<'a> {
    /// The style the table style gives the cell's row.
    fn row_style(&self) -> Option<&'a document::objects::RowCellStyle> {
        self.style.map(|style| {
            let kind = crate::entities::table::cell_role_kind(
                self.table,
                self.title_suppressed,
                self.header_suppressed,
                self.row_index,
                self.column_index,
            );
            match kind {
                0 => &style.title_row_style,
                1 => &style.header_row_style,
                _ => &style.data_row_style,
            }
        })
    }

    /// The style nearest to the cell that sets `property`.
    fn local(&self, property: CellStylePropertyFlags) -> Option<&'a document::entities::table::CellStyle> {
        crate::entities::table::style_for_property(
            self.table,
            self.row,
            self.column_index,
            self.cell,
            property,
        )
    }

    /// The first style, from the cell outwards, with its own border on `edge`.
    fn border_style(&self, edge: CellEdgeFlags) -> Option<&'a document::entities::table::CellStyle> {
        [
            self.cell.style.as_ref(),
            self.row.style.as_ref(),
            self.table
                .columns
                .get(self.column_index)
                .and_then(|column| column.style.as_ref()),
            self.table.base_style.as_ref(),
        ]
        .into_iter()
        .flatten()
        .find(|style| style.applied_border_edges.contains(edge))
    }

    fn fill_rows(&self, doc: &document::Document, sections: &mut [PropSection]) {
        self.text_and_fill_rows(sections);
        self.margin_and_border_rows(sections);
        // The picked-cell rows the table alone cannot resolve.
        if crate::entities::table::prop_cell_range().is_some() {
            self.picked_cell_rows(doc, sections);
            self.picked_border_rows(doc, sections);
            self.picked_margin_rows(sections);
        }
    }

    /// Alignment, text, colours and data of the cell.
    fn text_and_fill_rows(&self, sections: &mut [PropSection]) {
        let Self {
            table,
            row,
            cell,
            column_index,
            ..
        } = *self;
        let document_row_style = self.row_style();
        let local = |property| self.local(property);
        let alignment = local(CellStylePropertyFlags::ALIGNMENT)
            .map(|style| style.alignment)
            .or_else(|| document_row_style.map(|style| style.alignment as i32))
            .unwrap_or(5);
        let alignment = match alignment {
            1 => "Top Left",
            2 => "Top Center",
            3 => "Top Right",
            4 => "Middle Left",
            6 => "Middle Right",
            7 => "Bottom Left",
            8 => "Bottom Center",
            9 => "Bottom Right",
            _ => "Middle Center",
        };
        update_row_text(sections, "tbl_cell_alignment", alignment.to_string());

        let text_style_name = local(CellStylePropertyFlags::TEXT_STYLE)
            .map(|style| style.text_style_name.clone())
            .filter(|name| !name.is_empty())
            .or_else(|| {
                document_row_style
                    .map(|style| style.text_style_name.clone())
                    .filter(|name| !name.is_empty())
            })
            .unwrap_or_else(|| "Standard".to_string());
        update_row_text(sections, "tbl_cell_text_style", text_style_name);
        let text_height = crate::entities::table::panel_cell_text_height(
            table,
            row,
            column_index,
            cell,
            document_row_style.map(|style| style.text_height),
        );
        update_row_text(
            sections,
            "tbl_cell_text_height",
            crate::entities::common::format_length(text_height),
        );
        let content_color = local(CellStylePropertyFlags::CONTENT_COLOR)
            .map(|style| style.content_color)
            .or_else(|| document_row_style.map(|style| style.text_color))
            .unwrap_or(document::types::Color::ByBlock);
        update_row_color(sections, "tbl_cell_content_color", content_color);
        let background_style = local(CellStylePropertyFlags::BACKGROUND_COLOR);
        let background_color = background_style
            .map(|style| style.background_color)
            .or_else(|| document_row_style.map(|style| style.fill_color))
            .unwrap_or(document::types::Color::ByBlock);
        update_row_color(
            sections,
            "tbl_cell_background_color",
            background_color,
        );
        update_row_toggle(
            sections,
            "tbl_cell_fill",
            background_style
                .map(|style| style.fill_enabled)
                .or_else(|| document_row_style.map(|style| style.fill_enabled))
                .unwrap_or(false),
        );
        let format = Some(crate::entities::table::cell_value_picture(
            row,
            column_index,
            table,
            cell,
        ))
        .filter(|picture| {
            !picture.is_empty()
                || local(CellStylePropertyFlags::DATA_FORMAT).is_some()
        })
        .or_else(|| document_row_style.map(|style| style.format_string.clone()))
        .unwrap_or_default();
        update_row_text(sections, "tbl_cell_format", format);
        let data_type = cell
            .contents
            .first()
            .map(|content| content.value.value_type)
            .filter(|kind| *kind != CellValueType::Unknown)
            .or_else(|| {
                local(CellStylePropertyFlags::DATA_TYPE).map(|style| {
                    CellValueType::from(style.value_data_type.max(0) as u32)
                })
            })
            .or_else(|| {
                document_row_style
                    .map(|style| CellValueType::from(style.data_type.max(0) as u32))
            })
            .unwrap_or(CellValueType::String);
        let data_type = match data_type {
            CellValueType::Long => "Integer",
            CellValueType::Double => "Decimal",
            CellValueType::Date => "Date",
            CellValueType::Point2D => "Point 2D",
            CellValueType::Point3D => "Point 3D",
            CellValueType::Handle => "Handle",
            _ => "Text",
        };
        update_row_text(sections, "tbl_cell_data_type", data_type.to_string());
    }

    /// The margins of the cell and which of its borders are drawn.
    fn margin_and_border_rows(&self, sections: &mut [PropSection]) {
        let Self {
            horizontal_margin,
            vertical_margin,
            ..
        } = *self;
        let document_row_style = self.row_style();
        let local = |property| self.local(property);
        for (field, property, fallback) in [
            (
                "tbl_cell_margin_left",
                CellStylePropertyFlags::MARGIN_LEFT,
                horizontal_margin,
            ),
            (
                "tbl_cell_margin_top",
                CellStylePropertyFlags::MARGIN_TOP,
                vertical_margin,
            ),
            (
                "tbl_cell_margin_right",
                CellStylePropertyFlags::MARGIN_RIGHT,
                horizontal_margin,
            ),
            (
                "tbl_cell_margin_bottom",
                CellStylePropertyFlags::MARGIN_BOTTOM,
                vertical_margin,
            ),
        ] {
            let value = local(property)
                .map(|style| match field {
                    "tbl_cell_margin_left" => style.margin_left,
                    "tbl_cell_margin_top" => style.margin_top,
                    "tbl_cell_margin_right" => style.margin_right,
                    _ => style.margin_bottom,
                })
                .unwrap_or(fallback);
            update_row_text(
                sections,
                field,
                crate::entities::common::format_length(value),
            );
        }

        let border_visible = |edge: CellEdgeFlags| {
            if let Some(style) = self.border_style(edge) {
                return if edge == CellEdgeFlags::TOP {
                    !style.top_border.invisible
                } else if edge == CellEdgeFlags::RIGHT {
                    !style.right_border.invisible
                } else if edge == CellEdgeFlags::BOTTOM {
                    !style.bottom_border.invisible
                } else {
                    !style.left_border.invisible
                };
            }
            document_row_style
                .map(|style| {
                    if edge == CellEdgeFlags::TOP {
                        !style.top_border.is_invisible
                    } else if edge == CellEdgeFlags::RIGHT {
                        !style.right_border.is_invisible
                    } else if edge == CellEdgeFlags::BOTTOM {
                        !style.bottom_border.is_invisible
                    } else {
                        !style.left_border.is_invisible
                    }
                })
                .unwrap_or(true)
        };
        for (field, edge) in [
            ("tbl_cell_border_top", CellEdgeFlags::TOP),
            ("tbl_cell_border_right", CellEdgeFlags::RIGHT),
            ("tbl_cell_border_bottom", CellEdgeFlags::BOTTOM),
            ("tbl_cell_border_left", CellEdgeFlags::LEFT),
        ] {
            update_row_toggle(sections, field, border_visible(edge));
        }
    }

    /// What a field cell reads, its row style and its background.
    fn picked_cell_rows(&self, doc: &document::Document, sections: &mut [PropSection]) {
        let Self {
            table,
            cell,
            row_index,
            title_suppressed,
            header_suppressed,
            ..
        } = *self;
        let document_row_style = self.row_style();
        let local = |property| self.local(property);
        let background_style = local(CellStylePropertyFlags::BACKGROUND_COLOR);
        // A field shows the text it evaluates to.
        if let Some(field) = cell
            .contents
            .first()
            .and_then(|content| content.field_handle)
        {
            if let Some(text) = crate::entities::field::cell_text(
                doc,
                field,
                table.common.handle,
            ) {
                update_row_text(sections, "tbl_cell_text", text);
            }
        }
        let role = crate::entities::table::row_role_kind(
            table,
            title_suppressed,
            header_suppressed,
            row_index,
        );
        update_row_text(
            sections,
            "tbl_cell_row_style",
            ["Title", "Header", "Data"][role.min(2) as usize].to_string(),
        );
        if background_style.is_none() {
            let name = document_row_style
                .filter(|style| style.fill_enabled)
                .map(|style| {
                    crate::entities::table::cell_color_name(style.fill_color)
                })
                .unwrap_or_else(|| "None".to_string());
            set_choice_with(sections, "tbl_cell_bg", name);
        }
    }

    /// Colour, weight and linetype of the top border.
    fn picked_border_rows(&self, doc: &document::Document, sections: &mut [PropSection]) {
        let document_row_style = self.row_style();
        let local_border = self
            .border_style(CellEdgeFlags::TOP)
            .map(|style| &style.top_border);
        let (border_color, border_lw) = match local_border {
            Some(border) => (border.color, border.line_weight),
            None => document_row_style.map_or(
                (
                    document::types::Color::ByBlock,
                    document::types::LineWeight::ByBlock,
                ),
                |style| (style.top_border.color, style.top_border.line_weight),
            ),
        };
        set_choice_with(
            sections,
            "tbl_cell_border_color",
            crate::entities::table::cell_color_name(border_color),
        );
        for section in sections.iter_mut() {
            if let Some(property) = section
                .props
                .iter_mut()
                .find(|property| property.field == "tbl_cell_border_lw")
            {
                if let crate::scene::model::object::PropValue::FieldLwChoice {
                    value,
                    ..
                } = &mut property.value
                {
                    *value = border_lw;
                }
            }
        }
        let linetype = local_border
            .and_then(|border| border.line_type_handle)
            .and_then(|handle| {
                doc.line_types.iter().find(|lt| lt.handle == handle)
            })
            .map(|lt| lt.name.clone())
            .unwrap_or_else(|| "ByBlock".to_string());
        let mut linetypes = vec!["ByBlock".to_string(), "ByLayer".to_string()];
        linetypes.extend(
            doc.line_types
                .iter()
                .map(|lt| lt.name.clone())
                .filter(|name| {
                    !name.eq_ignore_ascii_case("ByBlock")
                        && !name.eq_ignore_ascii_case("ByLayer")
                }),
        );
        set_row_value(
            sections,
            "tbl_cell_border_lt",
            crate::scene::model::object::PropValue::Choice {
                selected: linetype,
                options: linetypes,
            },
        );
    }

    /// The two margins of the picked cells and the category of an empty one.
    fn picked_margin_rows(&self, sections: &mut [PropSection]) {
        let Self {
            table,
            row,
            cell,
            column_index,
            horizontal_margin,
            vertical_margin,
            ..
        } = *self;
        let document_row_style = self.row_style();
        let local = |property| self.local(property);
        let margin = |property, fallback: f64, left: bool| {
            local(property)
                .map(|style| {
                    if left {
                        style.margin_left
                    } else {
                        style.margin_top
                    }
                })
                .unwrap_or(fallback)
        };
        update_row_text(
            sections,
            "tbl_cell_hmargin",
            crate::entities::common::format_length(margin(
                CellStylePropertyFlags::MARGIN_LEFT,
                horizontal_margin,
                true,
            )),
        );
        update_row_text(
            sections,
            "tbl_cell_vmargin",
            crate::entities::common::format_length(margin(
                CellStylePropertyFlags::MARGIN_TOP,
                vertical_margin,
                false,
            )),
        );
        if crate::entities::table::cell_value_type(
            row,
            column_index,
            table,
            cell,
        )
        .is_none()
        {
            if let Some(style) = document_row_style {
                update_row_text(
                    sections,
                    "tbl_cell_data_category",
                    crate::entities::table::cell_data_category(
                        style.data_type,
                        style.unit_type,
                    )
                    .to_string(),
                );
            }
        }
    }
}

impl OpenCADStudio {
    /// Sections and title of the Properties panel's single-object page for
    /// `handle` — also what the node graph shows as a node's ports.
    #[allow(clippy::ptr_arg)]
    pub(in crate::app) fn entity_property_sections(
        &self,
        i: usize,
        handle: Handle,
        source_entity: &EntityType,
        text_style_names: &Vec<String>,
        annotation_scale_handle: Option<Handle>,
        prop_vertex: usize,
    ) -> (Vec<crate::scene::model::object::PropSection>, String) {
        let contextual = crate::scene::annotative::entity_for_annotation_context(
            &self.tabs[i].scene.session.document,
            source_entity,
            annotation_scale_handle,
        );
        let plane = if self.tabs[i].editing_model_space() {
            self.tabs[i].ucs_xform().working_plane()
        } else {
            crate::command::WorkingPlane::default()
        };
        let display_entity = dispatch::entity_in_working_plane(contextual.as_ref(), plane);
        let entity = &display_entity;
        let group_names = self.tabs[i].scene.session.group_names_for_entity(handle);
        let compact_solid = crate::scene::model::solid_history::has_compact_solid_properties(
            &self.tabs[i].scene.session.document,
            handle,
        );
        let mut sections = dispatch::properties_sectioned(handle, entity, text_style_names);
        if compact_solid {
            retain_compact_solid_sections(&mut sections);
        }
        sections.extend(crate::scene::model::solid_history::primitive_properties(
            &self.tabs[i].scene.session.document,
            handle,
        ));
        // The civil rows (a parcel's address and tax id among them) come
        // before the record's raw field dump, so they show without scrolling.
        let civil = crate::entities::civil::properties(entity, &self.tabs[i].scene.session.document);
        let raw = crate::t!("Record Fields");
        let at = sections.iter().position(|s| s.title == raw.as_ref()).unwrap_or(sections.len());
        let composite = crate::app::commands::composite_surface::properties(&self.tabs[i].scene, handle);
        let arch = crate::entities::arch::properties(entity, &self.tabs[i].scene.session.document);
        sections.splice(at..at, civil.into_iter().chain(arch).chain(composite));

        // Turn the Material row into an editable picker: the source
        // options (ByLayer / ByBlock) plus every named material the
        // drawing defines. A custom flag (3) shows the stored handle's
        // material name as the selection.
        let doc = &self.tabs[i].scene.session.document;
        fill_material_row(&mut sections, doc, crate::scene::creation_style::material_label(doc, entity.common()));

        Self::color_and_style_sections(doc, entity, &mut sections);

        self.mass_properties(i, handle, entity, compact_solid, &mut sections);

        self.object_data_rows(i, handle, entity, compact_solid, &mut sections);

        self.source_data_sections(source_entity, &mut sections);

        if let document::EntityType::Insert(ins) = entity {
            self.uniform_scale_row(i, handle, ins, &mut sections);
        }

        Self::plot_style_row(&self.tabs[i].scene.session.document, entity, &mut sections);

        if let document::EntityType::MultiLeader(ml) = entity {
            let doc = &self.tabs[i].scene.session.document;
            Self::leader_block_section(doc, ml, &mut sections);
            Self::leader_choice_rows(doc, ml, text_style_names, &mut sections);
        }

        if let document::EntityType::Viewport(vp) = entity {
            self.viewport_rows(i, handle, vp, &mut sections);
        }

        self.association_rows(i, handle, entity, &mut sections);

        if let Some(section) = follow_section(&self.tabs[i].scene.session.document, handle) {
            sections.push(section);
        }

        if let document::EntityType::Dimension(d) = entity {
            self.dimension_rows(i, d, &mut sections);
        }

        self.document_rows(i, handle, entity, text_style_names, prop_vertex, &mut sections);
        let doc = &self.tabs[i].scene.session.document;

        Self::annotative_rows(doc, entity, &mut sections);
        self.annotative_hatch_rows(i, entity, annotation_scale_handle, &mut sections);
        self.annotative_text_rows(i, entity, annotation_scale_handle, &mut sections);

        if !group_names.is_empty() {
            let label = group_names.join(", ");
            if let Some(general) = sections.first_mut() {
                general.props.push(crate::scene::model::object::Property {
                    label: t!("Group").into_owned(),
                    field: "group",
                    value: crate::scene::model::object::PropValue::ReadOnly(label),
                });
            }
        }
        if compact_solid {
            retain_compact_solid_sections(&mut sections);
        }
        if let document::EntityType::Ole2Frame(ole) = entity {
            self.fill_ole_rows(i, handle, ole, &mut sections);
        }
        // A parcel's palette (measured): Information, General, Data — no
        // class or raw record rows, no 3D Visualization, no Transparency.
        if crate::entities::civil::is_parcel(entity) {
            sections = parcel_sections(sections);
        }
        let title = self.object_title(i, handle, entity);
        let (sections, title) = self.constraint_page(i, handle, entity, sections, title);

        // A plugin-declared class identity (API v10) qualifies the title as
        // "<Label> (<Native>)" while one of the live loaded plugins declares
        // a label for this entity's XDATA class key; without one the title is
        // exactly the native type. Display-only — the key round-trips the
        // drawing, the label never does.
        let title = crate::plugin::entity_labels::display_type_title(
            crate::plugin::entity_labels::custom_entity_class_label(
                &self.plugin_ui.disabled_plugins,
                source_entity,
            ),
            title,
        );
        (sections, title)
    }

    /// The rows read from the object's own data, and a dimension's points on
    /// an IFC reference that were not found.
    fn object_data_rows(
        &self,
        i: usize,
        handle: Handle,
        entity: &EntityType,
        compact_solid: bool,
        sections: &mut Vec<PropSection>,
    ) {
        if !compact_solid {
            let mut object_sections = crate::entities::object_data::sections(
                &self.tabs[i].scene.session.document,
                &self.tabs[i].scene.caches.object_data_cache,
                handle,
                entity,
            );
            let scope = self.tabs[i].current_parametric_scope();
            let constrained = self.tabs[i]
                .scene
                .parametric_constraint_set(scope)
                .is_some_and(|set| set.constraints_touching(handle).next().is_some());
            if constrained {
                object_sections.retain(|section| section.title != "Associative Data");
            }
            sections.extend(object_sections);
        }

        if matches!(entity, document::EntityType::Dimension(_)) {
            let document = &self.tabs[i].scene.session.document;
            let count = crate::io::xref::ifc_slice::unresolved(document, Some(handle), None);
            if count > 0 {
                sections.push(crate::scene::model::object::PropSection {
                    title: "IFC XREF".into(),
                    props: vec![crate::entities::common::ro_prop(
                        "Unresolved points",
                        "ifc_xref_unresolved",
                        format!("{count} (value may be stale). Use DIMREASSOCIATE."),
                    )],
                });
            }
        }
    }

    /// The colour book entry and the visual styles the object names.
    fn color_and_style_sections(doc: &document::Document, entity: &EntityType, sections: &mut Vec<PropSection>) {
        let common = entity.common();
        let named_color = common
            .color_book_handle
            .filter(|handle| handle.is_valid())
            .and_then(|handle| doc.objects.get(&handle))
            .and_then(|object| match object {
                document::objects::ObjectType::BookColor(book) => {
                    Some((book.color, book.book_name.clone(), book.color_name.clone()))
                }
                _ => None,
            })
            .or_else(|| {
                let identity = common.color_name.as_deref()?;
                let (book_name, color_name) = identity
                    .split_once('$')
                    .map(|(book, color)| (book.to_string(), color.to_string()))
                    .unwrap_or_else(|| (String::new(), identity.to_string()));
                Some((common.color, book_name, color_name))
            });
        if let Some((color, book_name, color_name)) = named_color {
            for section in sections.iter_mut() {
                if let Some(row) = section.props.iter_mut().find(|row| row.field == "color") {
                    row.value = crate::scene::model::object::PropValue::NamedColorChoice {
                        color,
                        name: color_name.clone(),
                    };
                }
            }
            use crate::entities::common::ro_prop;
            let mut props = Vec::new();
            if !book_name.is_empty() {
                props.push(ro_prop(t!("Book").as_ref(), "book_color_book", book_name));
            }
            props.push(ro_prop(
                t!("Color Name").as_ref(),
                "book_color_name",
                color_name,
            ));
            props.push(ro_prop(
                t!("Color").as_ref(),
                "book_color_value",
                format!("{:?}", color),
            ));
            sections.push(crate::scene::model::object::PropSection {
                title: t!("Color Book").into_owned(),
                props,
            });
        }

        let style_handles = [
            ("Full", common.full_visual_style_handle),
            ("Face", common.face_visual_style_handle),
            ("Edge", common.edge_visual_style_handle),
        ];
        for (scope, handle) in style_handles {
            let Some((handle, style)) =
                handle
                    .filter(|handle| handle.is_valid())
                    .and_then(|handle| {
                        doc.objects.get(&handle).and_then(|object| match object {
                            document::objects::ObjectType::VisualStyle(style) => {
                                Some((handle, style))
                            }
                            _ => None,
                        })
                    })
            else {
                continue;
            };
            use crate::entities::common::ro_prop;
            sections.push(crate::scene::model::object::PropSection {
                title: t!("%{scope} Visual Style", scope = scope).into_owned(),
                props: vec![
                    ro_prop(
                        t!("Handle").as_ref(),
                        "vs_handle",
                        format!("{:X}", handle.value()),
                    ),
                    ro_prop(
                        t!("Description").as_ref(),
                        "vs_description",
                        style.description.clone(),
                    ),
                    ro_prop(t!("Type").as_ref(), "vs_type", style.style_type.to_string()),
                    ro_prop(
                        t!("Face").as_ref(),
                        "vs_face",
                        format!(
                            "lighting {}; quality {}; color {}; modifiers {}",
                            style.face_lighting_model,
                            style.face_lighting_quality,
                            style.face_color_mode,
                            style.face_modifier
                        ),
                    ),
                    ro_prop(
                        t!("Edges").as_ref(),
                        "vs_edges",
                        format!("model {}; style {}", style.edge_model, style.edge_style),
                    ),
                    ro_prop(
                        t!("Extended Lighting").as_ref(),
                        "vs_extended_lighting",
                        style.extended_lighting_model.to_string(),
                    ),
                    ro_prop(
                        t!("Internal").as_ref(),
                        "vs_internal",
                        style.internal_use_only.to_string(),
                    ),
                    ro_prop(
                        t!("Property Bag").as_ref(),
                        "vs_properties",
                        visual_style_properties_text(style),
                    ),
                ],
            });
        }
    }

    /// What the solid or mesh shown measures.
    fn mass_properties(
        &self,
        i: usize,
        handle: Handle,
        entity: &EntityType,
        compact_solid: bool,
        sections: &mut Vec<PropSection>,
    ) {
        if matches!(
            entity,
            document::EntityType::Solid3D(_)
                | document::EntityType::Body(_)
                | document::EntityType::Surface(_)
                | document::EntityType::Mesh(_)
                | document::EntityType::PolygonMesh(_)
                | document::EntityType::PolyfaceMesh(_)
        ) {
            if let Some(mesh) = self.tabs[i]
                .scene
                .models.meshes
                .get(&handle)
                .or_else(|| self.tabs[i].scene.models.block_meshes.get(&handle))
            {
                use crate::entities::common::ro_prop;
                let metrics = mesh.metrics;
                let triple = |values: [f64; 3]| {
                    format!("{:.6}, {:.6}, {:.6}", values[0], values[1], values[2])
                };
                let mut props = if compact_solid {
                    vec![ro_prop(
                        t!("Centroid").as_ref(),
                        "mesh_centroid",
                        triple(metrics.centroid),
                    )]
                } else {
                    vec![
                        ro_prop(
                            t!("Vertices").as_ref(),
                            "mesh_vertices",
                            metrics.vertices.to_string(),
                        ),
                        ro_prop(
                            t!("Triangles").as_ref(),
                            "mesh_triangles",
                            metrics.triangles.to_string(),
                        ),
                        ro_prop(
                            t!("Surface Area").as_ref(),
                            "mesh_surface_area",
                            format!("{:.6}", metrics.surface_area),
                        ),
                        ro_prop(
                            t!("Centroid").as_ref(),
                            "mesh_centroid",
                            triple(metrics.centroid),
                        ),
                        ro_prop(
                            t!("Tessellation").as_ref(),
                            "mesh_complete",
                            if mesh.complete { "Complete" } else { "Partial" },
                        ),
                    ]
                };
                if mesh.complete
                    && matches!(
                        entity,
                        document::EntityType::Solid3D(_) | document::EntityType::Body(_)
                    )
                {
                    let closed_props = vec![
                        ro_prop(
                            t!("Moment of inertia").as_ref(),
                            "mesh_moment_of_inertia",
                            triple(metrics.moment_of_inertia),
                        ),
                        ro_prop(
                            t!("Principal directions").as_ref(),
                            "mesh_principal_directions",
                            metrics
                                .principal_directions
                                .as_chunks::<3>().0.iter()
                                .map(|axis| {
                                    format!("({:.6}, {:.6}, {:.6})", axis[0], axis[1], axis[2])
                                })
                                .collect::<Vec<_>>()
                                .join(", "),
                        ),
                        ro_prop(
                            t!("Principal moments").as_ref(),
                            "mesh_principal_moments",
                            triple(metrics.principal_moments),
                        ),
                        ro_prop(
                            t!("Product of inertia").as_ref(),
                            "mesh_product_of_inertia",
                            triple(metrics.product_of_inertia),
                        ),
                        ro_prop(
                            t!("Radii of gyration").as_ref(),
                            "mesh_radii_of_gyration",
                            triple(metrics.radii_of_gyration),
                        ),
                        ro_prop(
                            t!("Volume").as_ref(),
                            "mesh_volume",
                            format!("{:.6}", metrics.volume),
                        ),
                    ];
                    match closed_props.split_last() {
                        Some((volume, others)) if !compact_solid => {
                            props.insert(3, volume.clone());
                            props.extend_from_slice(others);
                        }
                        _ => props.extend(closed_props),
                    }
                }
                sections.push(crate::scene::model::object::PropSection {
                    title: t!("Mass Properties").into_owned(),
                    props,
                });
            }
        }
    }

    /// Where the object came from: its building model source and extended data.
    fn source_data_sections(&self, source_entity: &EntityType, sections: &mut Vec<PropSection>) {
        use crate::entities::common::ro_prop;
        let common = source_entity.common();
        let xd = &common.extended_data;
        let ifc_source = crate::ifc_plan::source::read(common);
        if let Some(source) = &ifc_source {
            let mut props = Vec::new();
            if let Some(file) = source.file {
                props.push(ro_prop(
                    &crate::tr!("ifc2plan", "source-file"),
                    "ifc_file",
                    file,
                ));
            }
            for (index, element) in source.elements.iter().enumerate() {
                let (field, label) = if element.global_id.is_empty() {
                    ("ifc_step_id", format!("#{}", element.step_id))
                } else {
                    ("ifc_global_id", element.global_id.to_owned())
                };
                let title = if source.elements.len() == 1 {
                    element.ifc_type.to_owned()
                } else {
                    format!("{} {}", index + 1, element.ifc_type)
                };
                props.push(ro_prop(&title, field, label));
            }
            sections.push(crate::scene::model::object::PropSection {
                title: crate::tr!("ifc2plan", "source"),
                props,
            });
        }
        if !xd.is_empty() && !matches!(source_entity, document::EntityType::Ole2Frame(_)) {
            // A loaded plugin's declared `key=value` strings are rows of
            // their own section (#4962); that record's raw row goes.
            let declared = self.plugin_xdata_property_sections(xd);
            for (_, section) in &declared {
                sections.push(section.clone());
            }
            let mut xd_props = Vec::new();
            // A string's name (a DXF's name tag) is a row of its
            // own; the raw record it came from is not repeated below.
            let string_name = crate::app::commands::string_name::record(xd);
            if let Some((_, name)) = string_name {
                sections.push(crate::scene::model::object::PropSection {
                    title: t!("String").into_owned(),
                    props: vec![ro_prop(t!("String name").as_ref(), "string_name", name.to_string())],
                });
            }
            // A hyperlink shows on its own row; inspection data is the
            // dimension's own; a centre object's association shows as its
            // own Geometry rows (the stored object carries no such data).
            for rec in xd.records().iter().filter(|rec| {
                rec.application_name != crate::scene::hyperlink::APP
                    && rec.application_name != crate::entities::dim_inspect::APP
                    && rec.application_name
                        != document::entities::CENTERMARK_XDATA_APPLICATION
                    && rec.application_name
                        != document::entities::CENTERLINE_XDATA_APPLICATION
                    // A cloud's arc length is its Arc Length row.
                    && rec.application_name != crate::entities::revcloud::APP
                    && !(ifc_source.is_some() && rec.application_name == crate::ifc_plan::source::APPLICATION)
                    && !declared.iter().any(|(app, _)| app.eq_ignore_ascii_case(&rec.application_name))
                    && !string_name.is_some_and(|(app, _)| app == rec.application_name)
            }) {
                let value_text = rec
                    .values
                    .iter()
                    .map(|value| format!("{value:?}"))
                    .collect::<Vec<_>>()
                    .join(", ");
                xd_props.push(ro_prop(
                    t!("Application").as_ref(),
                    "xdata_value",
                    format!("{}: {value_text}", rec.application_name),
                ));
            }
            if !xd_props.is_empty() {
                sections.push(crate::scene::model::object::PropSection {
                    title: t!("Extended Data").into_owned(),
                    props: xd_props,
                });
            }
        }
    }

    /// Uniform-scale checkbox for block references (#427):
    /// while the three scale factors are equal (and the user
    /// hasn't opted into per-axis editing) the panel shows one
    /// Scale row plus a checked "Uniform scale" box; unchecking
    /// expands the familiar Scale X/Y/Z rows.
    fn uniform_scale_row(
        &self,
        i: usize,
        handle: Handle,
        ins: &document::entities::Insert,
        sections: &mut [PropSection],
    ) {
        let eq = (ins.x_scale() - ins.y_scale()).abs() < 1e-12
            && (ins.x_scale() - ins.z_scale()).abs() < 1e-12;
        let uniform = eq && !self.tabs[i].props_asym_scale.contains(&handle.value());
        for section in sections.iter_mut() {
            let Some(xi) = section.props.iter().position(|p| p.field == "x_scale") else {
                continue;
            };
            let toggle = crate::scene::model::object::Property {
                label: t!("Uniform scale").into_owned(),
                field: "ins_uniform",
                value: crate::scene::model::object::PropValue::BoolToggle {
                    field: "ins_uniform",
                    value: uniform,
                },
            };
            if uniform {
                section
                    .props
                    .retain(|p| p.field != "y_scale" && p.field != "z_scale");
                let xi = section
                    .props
                    .iter()
                    .position(|p| p.field == "x_scale")
                    .unwrap_or(xi.min(section.props.len()));
                section.props[xi] = crate::entities::common::edit_factor_prop(
                    t!("Scale").as_ref(),
                    "u_scale",
                    ins.x_scale(),
                );
                section.props.insert(xi, toggle);
            } else {
                section.props.insert(xi, toggle);
            }
        }
    }

    /// A block-content leader lists its block's attribute values as a
    /// block reference does, under the block's name (#4926).
    fn leader_block_section(
        doc: &document::Document,
        ml: &document::entities::MultiLeader,
        sections: &mut Vec<PropSection>,
    ) {
        let definitions = crate::entities::multileader::block_content_definitions(doc, ml);
        let mut props: Vec<crate::scene::model::object::Property> = Vec::new();
        for (index, definition) in definitions.iter().enumerate() {
            if definition.flags.constant {
                continue;
            }
            let nth = definitions[..index].iter().filter(|d| d.tag == definition.tag).count();
            props.push(crate::scene::model::object::Property {
                label: definition.tag.clone(),
                field: "attr",
                value: crate::scene::model::object::PropValue::AttrText {
                    tag: definition.tag.clone(),
                    nth,
                    value: crate::entities::multileader::block_attribute_value(ml, definition, index),
                },
            });
        }
        let block = ml
            .block_content_handle
            .and_then(|h| doc.block_records.iter().find(|r| r.handle == h))
            .map(|r| r.name.clone());
        if let (false, Some(block)) = (props.is_empty(), block) {
            sections.push(crate::scene::model::object::PropSection {
                title: crate::entities::insert::attribute_section_title(&block),
                props,
            });
        }
    }

    /// Turn the MLEADER handle-backed rows (multileader style, text
    /// style, arrowhead block, leader linetype) into editable name
    /// pickers. The current handle resolves to a display name; the
    /// options list every candidate the drawing offers. Applying a
    /// pick resolves the name back to a handle in the update loop.
    fn leader_choice_rows(
        doc: &document::Document,
        ml: &document::entities::MultiLeader,
        text_style_names: &[String],
        sections: &mut [PropSection],
    ) {
        // Option lists.
        let mleader_styles: Vec<String> = doc
            .objects.values().filter_map(|o| match o {
                document::objects::ObjectType::MultiLeaderStyle(s) => Some(s.name.clone()),
                _ => None,
            })
            .collect();
        // ByLayer and ByBlock lead the list once (a leader with no
        // linetype handle draws ByBlock), then the drawing's linetypes.
        let ltype_names: Vec<String> = ["ByLayer".to_string(), "ByBlock".to_string()]
            .into_iter()
            .chain(doc.line_types.iter().map(|l| l.name.clone()).filter(|n| {
                !n.is_empty()
                    && !n.eq_ignore_ascii_case("ByLayer")
                    && !n.eq_ignore_ascii_case("ByBlock")
            }))
            .collect();
        // Arrowheads are blocks; the closed-filled default has no
        // block, so seed the list with it and add the arrowhead
        // blocks (leading underscore) present in the drawing.
        // Filled in below from the current arrowhead. (#1820)

        let block_names: Vec<String> = doc
            .block_records
            .iter()
            .map(|block| block.name.clone())
            .filter(|name| !name.is_empty() && !name.starts_with('*'))
            .collect();
        let tstyle_names = text_style_names.to_vec();
        // Currently selected names.
        let cur_style = ml
            .style_handle
            .and_then(|h| {
                doc.objects.iter().find_map(|(oh, o)| match o {
                    document::objects::ObjectType::MultiLeaderStyle(s) if *oh == h => {
                        Some(s.name.clone())
                    }
                    _ => None,
                })
            })
            .unwrap_or_else(|| "Standard".to_string());
        let cur_tstyle = ml
            .text_style_handle
            .and_then(|h| {
                doc.text_styles
                    .iter()
                    .find(|s| s.handle == h)
                    .map(|s| s.name.clone())
            })
            .unwrap_or_else(|| "Standard".to_string());
        let cur_arrow = crate::entities::arrowheads::label(
            doc,
            ml.arrowhead_handle.unwrap_or(document::Handle::NULL),
        );
        let arrow_names: Vec<String> =
            crate::entities::arrowheads::options([cur_arrow.as_str()]);
        let cur_ltype = ml
            .line_type_handle
            .and_then(|h| {
                doc.line_types
                    .iter()
                    .find(|l| l.handle == h)
                    .map(|l| l.name.clone())
            })
            .unwrap_or_else(|| "ByBlock".to_string());
        let cur_block = ml
            .block_content_handle
            .and_then(|handle| {
                doc.block_records
                    .iter()
                    .find(|block| block.handle == handle)
                    .map(|block| block.name.clone())
            })
            .unwrap_or_else(|| "(none)".to_string());
        let mut set_choice = |field: &str, selected: String, options: Vec<String>| {
            for section in sections.iter_mut() {
                if let Some(row) = section.props.iter_mut().find(|p| p.field == field) {
                    row.value = crate::scene::model::object::PropValue::Choice {
                        selected: selected.clone(),
                        options: options.clone(),
                    };
                }
            }
        };
        set_choice("mleader_style", cur_style, mleader_styles);
        set_choice("text_style_handle", cur_tstyle, tstyle_names);
        set_choice("arrowhead_handle", cur_arrow, arrow_names);
        set_choice("line_type_handle", cur_ltype, ltype_names);
        if !block_names.is_empty() {
            set_choice("block_content_handle", cur_block, block_names);
        }
    }

    /// Inject viewport-only properties that require doc access.
    fn viewport_rows(
        &self,
        i: usize,
        handle: Handle,
        vp: &document::entities::Viewport,
        sections: &mut [PropSection],
    ) {
        let frozen_names: Vec<String> = vp
            .frozen_layers
            .iter()
            .filter_map(|&h| {
                self.tabs[i]
                    .scene
                    .session.document
                    .layers
                    .iter()
                    .find(|l| l.handle == h)
                    .map(|l| l.name.clone())
            })
            .collect();

        // Collect available UCS names for the name picker.
        let ucs_names: Vec<String> = self.tabs[i]
            .scene
            .session.document
            .ucss
            .iter()
            .map(|u| u.name.clone())
            .filter(|n| !n.is_empty())
            .collect();

        // Current UCS name (resolved from vp.ucs_handle).
        let current_ucs = self.tabs[i]
            .scene
            .session.document
            .ucss
            .iter()
            .find(|u| u.handle == vp.ucs_handle)
            .map(|u| u.name.clone())
            .unwrap_or_default();

        // Collect available named view names.
        let view_names: Vec<String> = self.tabs[i]
            .scene
            .session.document
            .views
            .iter()
            .map(|v| v.name.clone())
            .filter(|n| !n.is_empty())
            .collect();

        // Beside "Layer property overrides", not at the end of Clipping.
        if let Some(geom) = sections
            .iter_mut()
            .find(|section| section.props.iter().any(|p| p.field == "vp_layer_overrides"))
        {
            geom.props.push(crate::scene::model::object::Property {
                label: t!("Frozen Layers").into_owned(),
                field: "frozen_layers",
                value: crate::scene::model::object::PropValue::PlainText(
                    frozen_names.join(", "),
                ),
            });
            if !ucs_names.is_empty() {
                geom.props.push(crate::scene::model::object::Property {
                    label: t!("UCS Name").into_owned(),
                    field: "vp_ucs_name",
                    value: crate::scene::model::object::PropValue::Choice {
                        selected: current_ucs,
                        options: ucs_names,
                    },
                });
            }
            if !view_names.is_empty() {
                geom.props.push(crate::scene::model::object::Property {
                    label: t!("Named View").into_owned(),
                    field: "vp_named_view",
                    value: crate::scene::model::object::PropValue::Choice {
                        selected: String::new(),
                        options: view_names,
                    },
                });
            }
        }

        self.add_viewport_name_row(i, &[handle], sections);
        self.add_view_template_rows(i, &[handle], sections);

        // The annotation scale is the drawing's own scale object, named
        // in the drawing's units.
        if let Some(name) = self.tabs[i].scene.viewport_annotation_scale_name(handle) {
            if let Some(prop) = sections
                .iter_mut()
                .flat_map(|section| section.props.iter_mut())
                .find(|p| p.field == "vp_anno_scale")
            {
                prop.value = crate::scene::model::object::PropValue::ReadOnly(name);
            }
        }

        // Drive the viewport scale picker from the drawing's
        // own scale list instead of a built-in set.
        let file_scales = self.tabs[i].scene.scale_list();
        if !file_scales.is_empty() {
            let eff =
                crate::scene::vp_effective_scale(vp.custom_scale, vp.view_height, vp.height);
            let selected = file_scales
                .iter()
                .find(|(_, _, f)| (f - eff).abs() < 0.001 * f.max(0.001))
                .map(|(n, _, _)| n.clone())
                // None of them: the bare factor. A ratio would name a
                // scale the drawing's units do not give it.
                .unwrap_or_else(|| crate::entities::common::format_decimal(eff));
            let options: Vec<String> = file_scales.iter().map(|(n, _, _)| n.clone()).collect();
            if let Some(prop) = sections
                .iter_mut()
                .flat_map(|section| section.props.iter_mut())
                .find(|p| p.field == "vscale_std")
            {
                prop.value =
                    crate::scene::model::object::PropValue::Choice { selected, options };
            }
        }
    }

    /// Whether a leader, a centre mark or a centre line follows its source.
    fn association_rows(
        &self,
        i: usize,
        handle: Handle,
        entity: &EntityType,
        sections: &mut [PropSection],
    ) {
        // Legacy leaders omit Handle and report annotation association.
        if let document::EntityType::Leader(leader) = entity {
            if let Some(general) = sections.first_mut() {
                general.props.retain(|property| property.field != "handle");
                let associative = !leader.annotation_handle.is_null()
                    && self.tabs[i]
                        .scene
                        .session.document
                        .get_entity(leader.annotation_handle)
                        .is_some();
                general.props.push(crate::scene::model::object::Property {
                    label: t!("Associative").into_owned(),
                    field: "associative",
                    value: crate::scene::model::object::PropValue::ReadOnly(
                        if associative { t!("Yes") } else { t!("No") }.into_owned(),
                    ),
                });
            }
        }

        // Centre marks and centre lines: the General rows end with whether
        // the object still follows its source (read-only), as the reference
        // lists them; a line's thickness and handle rows are not shown.
        if let Some((_, associated)) = self.tabs[i].scene.session.center_object_state(handle) {
            for section in sections.iter_mut() {
                section
                    .props
                    .retain(|property| !matches!(property.field, "handle" | "thickness"));
            }
            if let Some(general) = sections.first_mut() {
                general.props.push(crate::scene::model::object::Property {
                    label: t!("Associative").into_owned(),
                    field: "associative",
                    value: crate::scene::model::object::PropValue::ReadOnly(
                        if associated { t!("Yes") } else { t!("No") }.into_owned(),
                    ),
                });
            }
        }
    }

    /// Inject DimStyle picker + style-derived groups for Dimensions.
    fn dimension_rows(
        &self,
        i: usize,
        d: &document::entities::Dimension,
        sections: &mut Vec<PropSection>,
    ) {
        if let Some(general) = sections.first_mut() {
            general.props.retain(|property| property.field != "handle");
            let associative = crate::scene::dimension_assoc::dimension_is_associative(
                &self.tabs[i].scene.session.document,
                d.base().common.handle,
            );
            let statuses = self.tabs[i]
                .scene
                .dimension_association_status(d.base().common.handle);
            let slots = self.tabs[i]
                .scene
                .dimension_association_slot_points(d.base().common.handle)
                .len();
            let status =
                if statuses.is_empty() {
                    t!("Nonassociative")
                } else if statuses.iter().any(|(_, status)| {
                    matches!(status, crate::scene::ReferenceStatus::Broken(_))
                }) {
                    t!("Broken reference")
                } else if statuses.iter().any(|(_, status)| {
                    matches!(status, crate::scene::ReferenceStatus::Unresolved)
                }) {
                    t!("Unresolved reference")
                } else if statuses.len() < slots {
                    t!("Partially associated")
                } else {
                    t!("Associated")
                };
            general.props.push(crate::scene::model::object::Property {
                label: t!("Association status").into_owned(),
                field: "association_status",
                value: crate::scene::model::object::PropValue::ReadOnly(status.into_owned()),
            });
            general.props.push(crate::scene::model::object::Property {
                label: t!("Associative").into_owned(),
                field: "associative",
                value: crate::scene::model::object::PropValue::ReadOnly(
                    if associative { t!("Yes") } else { t!("No") }.into_owned(),
                ),
            });
        }
        let dim_style_names: Vec<String> = self.tabs[i]
            .scene
            .session.document
            .dim_styles
            .iter()
            .map(|s| s.name.clone())
            .filter(|n| !n.is_empty())
            .collect();
        if !dim_style_names.is_empty() {
            // Current style is already shown as text in the geom section;
            // replace/upgrade it to a Choice if we have a list.
            if let Some(prop) = sections
                .iter_mut()
                .flat_map(|section| section.props.iter_mut())
                .find(|property| property.field == "style_name")
            {
                let current = match &prop.value {
                    crate::scene::model::object::PropValue::PlainText(s) => s.clone(),
                    _ => String::new(),
                };
                prop.value = crate::scene::model::object::PropValue::Choice {
                    selected: current,
                    options: dim_style_names,
                };
            }
        }

        // Append the resolved dimension style's groups
        // (Lines & Arrows, Text, Fit, Units, Tolerances).
        let style_name = d.base().style_name.clone();
        if let Some(style) = self.tabs[i].scene.session.document.dim_styles.iter().find(|s| {
            s.name.eq_ignore_ascii_case(&style_name)
                || (style_name.trim().is_empty() && s.name.eq_ignore_ascii_case("Standard"))
        }) {
            sections.extend(crate::entities::dimension::style_sections(
                style,
                d,
                &self.tabs[i].scene.session.document,
            ));

            // Prefer entity-level dimension-variable overrides;
            // fall back to the assigned style values.
            use crate::entities::dim_override as dov;
            use crate::scene::model::object::PropValue;
            let dim_c = dov::color(&d.base().common.extended_data, dov::DIMCLRD)
                .unwrap_or_else(|| document::types::Color::from_index(style.dimclrd));
            set_row_value(
                sections,
                "dim_line_color",
                PropValue::ColorChoice(dim_c),
            );
            for (field, code, inherited) in [
                ("dim_ext_line_color", dov::DIMCLRE, style.dimclre),
                ("dim_text_color", dov::DIMCLRT, style.dimclrt),
            ] {
                let color = dov::color(&d.base().common.extended_data, code)
                    .unwrap_or_else(|| document::types::Color::from_index(inherited));
                set_row_value(sections, field, PropValue::ColorChoice(color));
            }
        }
    }

    /// Block reference: the referenced block's units and the
    /// unit-scale factor against the drawing's INSUNITS.
    fn block_reference_rows(
        &self,
        i: usize,
        handle: Handle,
        ins: &document::entities::Insert,
        sections: &mut Vec<PropSection>,
    ) {
        let doc = &self.tabs[i].scene.session.document;
        let host = doc.header.insertion_units;
        // An evaluated instance is named `*U…`; the row shows the
        // definition it belongs to, and that definition carries the
        // units the reference was authored in.
        let (display_name, definition, _) =
            crate::app::control::block_ops::resolve_effective_block(doc, ins);
        // The attributes group under the same name (#4965).
        let generated = crate::entities::insert::attribute_section_title(&ins.block_name);
        for section in sections.iter_mut().filter(|s| s.title == generated) {
            section.title = crate::entities::insert::attribute_section_title(&display_name);
        }
        let src = definition
            .and_then(|handle| {
                doc.block_records
                    .iter()
                    .find(|record| record.handle == handle)
            })
            .or_else(|| doc.block_records.get(&ins.block_name))
            .map(|record| record.units)
            .unwrap_or(0);
        set_row(sections, "block_unit", t!(insunits_name(src)).into_owned());
        let factor = insert_unit_scale(host, src).unwrap_or(1.0);
        set_row(sections, "unit_factor", format_unit_factor(factor));

        // Name row: editable for regular blocks — pick an
        // existing definition to re-point this reference, or
        // type a new name to rename the definition (every
        // insert of it follows). An evaluated reference names
        // the definition it came from, so the row stays
        // editable and shows that definition rather than the
        // generated record. A reference with no regular
        // definition behind it keeps the read-only row.
        let regular = |br: &document::tables::BlockRecord| {
            !br.is_anonymous() && !br.flags.is_xref && !br.name.contains('|')
        };
        let named = doc
            .block_records
            .get(&ins.block_name)
            .filter(|record| regular(record))
            .map(|record| record.name.clone())
            .or_else(|| {
                definition
                    .and_then(|handle| {
                        doc.block_records
                            .iter()
                            .find(|record| record.handle == handle)
                    })
                    .filter(|record| regular(record))
                    .map(|record| record.name.clone())
            });
        if let Some(value) = named {
            let mut options: Vec<String> = doc
                .block_records
                .iter()
                .filter(|br| regular(br))
                .map(|br| br.name.clone())
                .collect();
            options.sort_by_key(|a| a.to_lowercase());
            set_row_value(
                sections,
                "block",
                crate::scene::model::object::PropValue::EditChoice { value, options },
            );
        } else {
            set_row(sections, "block", display_name);
        }
        if let Some(br) = doc
            .block_records
            .get(&ins.block_name)
            .filter(|br| br.flags.is_xref || br.flags.is_xref_overlay)
        {
            let base_dir = self.tabs[i]
                .current_path
                .as_deref()
                .and_then(|p| p.parent())
                .map(|p| p.to_path_buf())
                .unwrap_or_else(|| std::path::PathBuf::from("."));
            let overrides =
                crate::io::xref::layer_overrides(doc, &br.name, &br.xref_path, &base_dir);
            xref_rows(sections, ins, &br.xref_path, factor, overrides);
        }
        let custom_properties = self.block_custom_properties(i, handle);
        if !custom_properties.is_empty() {
            sections.push(crate::scene::model::object::PropSection {
                title: t!("Custom").into_owned(),
                props: custom_properties,
            });
        }
        // An associative array's counts and spacings.
        if let Some(array) = crate::scene::assoc_array::array_of_insert(doc, handle) {
            sections.push(crate::scene::assoc_array::property_section(doc, &array));
        }
    }

    /// A dynamic block's visibility states, picked like its grip.
    fn block_custom_properties(
        &self,
        i: usize,
        handle: Handle,
    ) -> Vec<crate::scene::model::object::Property> {
        let doc = &self.tabs[i].scene.session.document;
        let baseline = self.tabs[i]
            .block_test
            .as_ref()
            .filter(|test| test.insert == handle)
            .map(|test| test.baseline.as_ref());
        let mut custom_properties = crate::scene::block_parameter_properties::properties(
            doc,
            baseline,
            self.tabs[i].id,
            handle,
        );
        if let Some(session) = self.nested_block_property_session(i, handle) {
            custom_properties.extend(Self::indexed_visibility_property(
                doc,
                self.tabs[i].id,
                handle,
            ));
            for property in &mut custom_properties {
                match &mut property.value {
                    PropValue::BlockNumber { key, .. }
                    | PropValue::BlockChoice { key, .. } => {
                        key.editor_session = Some(session);
                    }
                    _ => {}
                }
            }
        } else if self.tabs[i].active_block_edit_session().is_some() {
            for property in &mut custom_properties {
                property.value = match &property.value {
                    crate::scene::model::object::PropValue::BlockNumber {
                        value,
                        description,
                        ..
                    } => crate::scene::model::object::PropValue::ReadOnlyWithTooltip {
                        value: value.clone(),
                        tooltip: description.clone(),
                    },
                    crate::scene::model::object::PropValue::BlockChoice {
                        selected,
                        options,
                        description,
                        ..
                    } => crate::scene::model::object::PropValue::ReadOnlyWithTooltip {
                        value: crate::ui::properties::choice_cell_text(options, *selected),
                        tooltip: description.clone(),
                    },
                    value => value.clone(),
                };
            }
            if let Some(mut visibility) = Self::visibility_property(doc, handle) {
                if let PropValue::ChoiceWithTooltip {
                    selected, tooltip, ..
                } = visibility.value
                {
                    visibility.value = PropValue::ReadOnlyWithTooltip {
                        value: selected,
                        tooltip,
                    };
                    custom_properties.push(visibility);
                }
            }
        } else {
            custom_properties.extend(Self::visibility_property(doc, handle));
        }
        custom_properties.extend(Self::visible_blocks_property(doc, handle));
        // A BricsCAD parametric block's states, switched from a list
        // outside the Block Editor and Test Block.
        custom_properties.extend(Self::bricscad_visibility_properties(
            doc,
            self.tabs[i].id,
            handle,
            self.tabs[i].active_block_edit_session().is_none()
                && self.tabs[i].block_test.is_none(),
        ));
        custom_properties
    }

    /// Leader: text style / vertical text placement / overall
    /// scale come from its dimension style.
    fn leader_style_rows(
        doc: &document::Document,
        ld: &document::entities::Leader,
        sections: &mut [PropSection],
    ) {
        // Dim style row → dropdown of the drawing's dim styles.
        let names: Vec<String> = doc
            .dim_styles
            .iter()
            .map(|s| s.name.clone())
            .filter(|n| !n.is_empty())
            .collect();
        if !names.is_empty() {
            for section in sections.iter_mut() {
                if let Some(p) = section
                    .props
                    .iter_mut()
                    .find(|p| p.field == "dimension_style")
                {
                    let cur = match &p.value {
                        crate::scene::model::object::PropValue::PlainText(s) => s.clone(),
                        _ => ld.dimension_style.clone(),
                    };
                    p.value = crate::scene::model::object::PropValue::Choice {
                        selected: cur,
                        options: names.clone(),
                    };
                }
            }
        }
        // Resolve editable overrides from the assigned dimension style.
        if let Some(ds) = find_dim_style(doc, &ld.dimension_style) {
            use crate::entities::dim_override as dov;
            use crate::scene::model::object::PropValue;
            let xd = &ld.common.extended_data;

            // Arrow block (DIMLDRBLK): override handle → name,
            // else the style's arrow. Options are the arrowhead
            // blocks the drawing carries plus the default.
            let arrow_label = match dov::handle(xd, dov::DIMLDRBLK) {
                Some(h) => doc
                    .block_records
                    .iter()
                    .find(|b| b.handle == h)
                    .map(|b| arrowhead_label(&b.name))
                    .unwrap_or_else(|| "Closed filled".to_string()),
                None => leader_arrow_label(doc, ds, ld.arrow_enabled),
            };
            let mut arrow_opts: Vec<String> = std::iter::once("Closed filled".to_string())
                .chain(
                    doc.block_records
                        .iter()
                        .filter(|b| b.name.starts_with('_'))
                        .map(|b| arrowhead_label(&b.name)),
                )
                .collect();
            // Keep the current value selectable even when it
            // isn't in the standard list (e.g. "None", or a
            // style arrow whose block isn't underscore-named).
            if !arrow_opts.contains(&arrow_label) {
                arrow_opts.insert(0, arrow_label.clone());
            }
            set_row_value(
                sections,
                "arrow_block",
                PropValue::Choice {
                    selected: arrow_label,
                    options: arrow_opts,
                },
            );

            let asz = dov::real(xd, dov::DIMASZ).unwrap_or(ds.dimasz);
            set_row_value(
                sections,
                "arrow_size",
                PropValue::EditText(asz.to_string()),
            );

            let lwd = dov::int(xd, dov::DIMLWD).unwrap_or(ds.dimlwd);
            let lw_sel = dim_lineweight_label(lwd);
            let mut lw_opts = lineweight_options();
            if !lw_opts.contains(&lw_sel) {
                lw_opts.insert(0, lw_sel.clone());
            }
            set_row_value(
                sections,
                "dim_line_lw",
                PropValue::Choice {
                    selected: lw_sel,
                    options: lw_opts,
                },
            );

            // A per-object color override wins over the style.
            let dim_c = dov::color(xd, dov::DIMCLRD)
                .unwrap_or_else(|| document::types::Color::from_index(ds.dimclrd));
            set_row_value(
                sections,
                "dim_line_color",
                PropValue::ColorChoice(dim_c),
            );

            let gap = dov::real(xd, dov::DIMGAP).unwrap_or(ds.dimgap);
            set_row_value(
                sections,
                "text_offset",
                PropValue::EditText(gap.to_string()),
            );

            let tad = dov::int(xd, dov::DIMTAD).unwrap_or(ds.dimtad);
            set_row_value(
                sections,
                "text_pos_vert",
                PropValue::Choice {
                    selected: dimtad_label(tad).to_string(),
                    options: tad_options(),
                },
            );

            let scl = dov::real(xd, dov::DIMSCALE).unwrap_or(ds.dimscale);
            set_row_value(
                sections,
                "dim_scale_overall",
                PropValue::EditText(scl.to_string()),
            );
        }
    }

    /// Feature-control frame: FCF text style is the dimension
    /// style's DIMTXSTY.
    fn tolerance_rows(
        doc: &document::Document,
        tol: &document::entities::Tolerance,
        text_style_names: &[String],
        sections: &mut [PropSection],
    ) {
        use crate::entities::dim_override as dov;
        let style = crate::entities::tolerance::resolve_dim_style(tol, doc);
        let style_name = style.map(|entry| entry.name.clone()).unwrap_or_else(|| {
            if tol.dimension_style_name.trim().is_empty() {
                "Standard".to_string()
            } else {
                tol.dimension_style_name.clone()
            }
        });
        let mut dim_style_names: Vec<String> = doc
            .dim_styles
            .iter()
            .map(|entry| entry.name.clone())
            .filter(|name| !name.trim().is_empty())
            .collect();
        if !dim_style_names
            .iter()
            .any(|name| name.eq_ignore_ascii_case(&style_name))
        {
            dim_style_names.push(style_name.clone());
        }
        set_row_value(
            sections,
            "tol_dim_style",
            PropValue::Choice {
                selected: style_name,
                options: dim_style_names,
            },
        );

        let text_style_name = dov::handle(&tol.common.extended_data, dov::DIMTXSTY)
            .and_then(|handle| doc.text_styles.iter().find(|entry| entry.handle == handle))
            .map(|entry| entry.name.clone())
            .or_else(|| style.map(|entry| entry.dimtxsty.clone()))
            .unwrap_or_else(|| "Standard".to_string());
        let text_height_editable = doc
            .text_styles
            .iter()
            .find(|entry| entry.name.eq_ignore_ascii_case(&text_style_name))
            .is_none_or(|entry| !entry.has_fixed_height());
        let mut names = text_style_names.to_vec();
        if !names
            .iter()
            .any(|name| name.eq_ignore_ascii_case(&text_style_name))
        {
            names.push(text_style_name.clone());
        }
        set_row_value(
            sections,
            "tol_text_style",
            PropValue::Choice {
                selected: text_style_name,
                options: names,
            },
        );

        let height = dov::real(&tol.common.extended_data, dov::DIMTXT)
            .or_else(|| style.map(|entry| entry.dimtxt))
            .unwrap_or(tol.text_height);
        set_row_value(
            sections,
            "tol_text_height",
            if text_height_editable {
                PropValue::EditText(format!("{height:.4}"))
            } else {
                PropValue::ReadOnly(format!("{height:.4}"))
            },
        );
    }

    /// Table: its style, and the picked cell with what the style gives it.
    fn table_rows(
        doc: &document::Document,
        table: &document::entities::Table,
        prop_vertex: usize,
        sections: &mut [PropSection],
    ) {
        // A table shows its linetype scale but does not take one.
        set_row(
            sections,
            "linetype_scale",
            crate::entities::common::format_decimal(table.common.linetype_scale),
        );

        let mut names: Vec<String> = doc
            .objects
            .values()
            .filter_map(|object| match object {
                document::objects::ObjectType::TableStyle(style)
                    if !style.name.trim().is_empty() =>
                {
                    Some(style.name.clone())
                }
                _ => None,
            })
            .collect();
        names.sort_by_key(|name| name.to_ascii_lowercase());
        names.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
        let selected_style = table
            .table_style_handle
            .and_then(|handle| doc.objects.get(&handle))
            .and_then(|object| match object {
                document::objects::ObjectType::TableStyle(style) => Some(&**style),
                _ => None,
            });
        let selected = selected_style
            .map(|style| style.name.clone())
            .unwrap_or_else(|| "Standard".to_string());
        if !names
            .iter()
            .any(|name| name.eq_ignore_ascii_case(&selected))
        {
            names.insert(0, selected.clone());
        }
        set_row_value(
            sections,
            "tbl_style_handle",
            crate::scene::model::object::PropValue::Choice {
                selected,
                options: names,
            },
        );

        let title_suppressed =
            crate::entities::table::resolved_title_suppressed(table, selected_style);
        let header_suppressed =
            crate::entities::table::resolved_header_suppressed(table, selected_style);
        let flow_up = crate::entities::table::resolved_flow_up(table, selected_style);
        let (horizontal_margin, vertical_margin) =
            crate::entities::table::resolved_table_margins(table, selected_style);
        // A spacing the table never stored shows its default: five
        // and a half data-text heights (0.18 high text without data rows).
        if table.break_spacing <= 0.0 {
            update_row_text(
                sections,
                "tbl_break_spacing",
                crate::entities::common::format_length(
                    crate::entities::table::resolved_break_spacing(table, doc),
                ),
            );
        }
        update_row_toggle(sections, "tbl_title_suppressed", title_suppressed);
        update_row_toggle(sections, "tbl_header_suppressed", header_suppressed);
        update_row_text(
            sections,
            "tbl_flow_direction",
            if flow_up { t!("Up") } else { t!("Down") }.into_owned(),
        );
        update_row_text(
            sections,
            "tbl_horizontal_margin",
            crate::entities::common::format_length(horizontal_margin),
        );
        update_row_text(
            sections,
            "tbl_vertical_margin",
            crate::entities::common::format_length(vertical_margin),
        );

        let columns = table.column_count();
        if columns > 0 {
            let cell_index = prop_vertex
                .min(table.row_count().saturating_mul(columns).saturating_sub(1));
            let row_index = cell_index / columns;
            let column_index = cell_index % columns;
            if let (Some(row), Some(cell)) = (
                table.rows.get(row_index),
                table.cell(row_index, column_index),
            ) {
                let cell = CellShown {
                    table,
                    row,
                    cell,
                    row_index,
                    column_index,
                    title_suppressed,
                    header_suppressed,
                    horizontal_margin,
                    vertical_margin,
                    style: selected_style,
                };
                cell.fill_rows(doc, sections);
            }
        }
    }

    /// Annotative Yes/No + a conditional "Annotative scale" row.
    /// Annotative state and assigned scale names need the
    /// document, so they are resolved here.
    fn annotative_rows(doc: &document::Document, entity: &EntityType, sections: &mut [PropSection]) {
        // Which entities show an Annotative row, the field it uses,
        // and — for those that don't already carry the row
        // (dimension / table / tolerance) — the existing field to insert it
        // after. MLeader uses its editable toggle field.
        let anno: Option<(&str, Option<&str>)> = match entity {
            document::EntityType::Text(_)
            | document::EntityType::MText(_)
            | document::EntityType::Insert(_)
            | document::EntityType::Leader(_)
            | document::EntityType::Hatch(_) => Some(("annotative", None)),
            document::EntityType::MultiLeader(_) => Some(("annotative", None)),
            document::EntityType::Dimension(_) => Some(("annotative", Some("style_name"))),
            document::EntityType::Tolerance(_) => Some(("annotative", Some("tol_dim_style"))),
            _ => None,
        };
        if let Some((anno_field, insert_after)) = anno {
            let is_anno = crate::scene::annotative::is_annotative(doc, entity)
                || match entity {
                    document::EntityType::Dimension(dimension)
                        if matches!(**dimension, document::entities::Dimension::Arc(_)) =>
                    {
                        crate::scene::annotative::dim_style_is_annotative(
                            doc,
                            &dimension.base().style_name,
                        )
                    }
                    document::EntityType::Tolerance(_) => {
                        crate::scene::annotative::annotation_style_is_annotative(doc, entity)
                    }
                    document::EntityType::Leader(_) => {
                        crate::scene::annotative::annotation_style_is_annotative(doc, entity)
                    }
                    _ => false,
                };
            // Dimensions/tables/tolerances carry no Annotative row yet — add one
            // right after their style row.
            if let Some(anchor) = insert_after {
                insert_row_after(
                    sections,
                    anchor,
                    crate::entities::common::ro_prop(
                        t!("Annotative").as_ref(),
                        "annotative",
                        "No",
                    ),
                );
            }
            // Objects that carry a per-object annotation context
            // (MTEXT via its native flag, single-line TEXT via the
            // context alone) get an editable toggle: turning it on
            // synthesizes a real per-scale representation. The
            // remaining style-only types stay read-only.
            if anno_field == "annotative" {
                Self::annotative_choice(doc, entity, is_anno, sections);
            }
            if is_anno {
                Self::annotative_scale_rows(doc, entity, anno_field, sections);
            }
        }
    }

    /// The Annotative row: a choice where the object carries it, else what its style says.
    fn annotative_choice(
        doc: &document::Document,
        entity: &EntityType,
        is_anno: bool,
        sections: &mut [PropSection],
    ) {
        match entity {
            // The reference offers Yes/No; the choice
            // drives the same per-object toggle.
            document::EntityType::MText(t) => set_row_value(
                sections,
                "annotative",
                yes_no_choice(t.is_annotative || is_anno),
            ),
            document::EntityType::Dimension(dimension)
                if matches!(**dimension, document::entities::Dimension::Arc(_)) =>
            {
                set_row(
                    sections,
                    "annotative",
                    if is_anno { t!("Yes") } else { t!("No") }.into_owned(),
                )
            }
            document::EntityType::Leader(_)
                if crate::scene::annotative::annotation_style_is_annotative(
                    doc, entity,
                ) =>
            {
                set_row(sections, "annotative", t!("Yes").into_owned())
            }
            // A block reference is annotative as its definition
            // is: read-only here, as the reference shows it.
            document::EntityType::Insert(_) => set_row(
                sections,
                "annotative",
                if is_anno { t!("Yes") } else { t!("No") }.into_owned(),
            ),
            document::EntityType::Text(_)
            | document::EntityType::Leader(_)
            | document::EntityType::Hatch(_)
            | document::EntityType::Dimension(_)
            | document::EntityType::MultiLeader(_) => {
                set_row_value(sections, "annotative", yes_no_choice(is_anno))
            }
            _ => set_row(
                sections,
                "annotative",
                if is_anno { t!("Yes") } else { t!("No") }.into_owned(),
            ),
        }
    }

    /// The scale the object is shown at, after its Annotative row.
    fn annotative_scale_rows(
        doc: &document::Document,
        entity: &EntityType,
        anno_field: &'static str,
        sections: &mut [PropSection],
    ) {
        let memberships = crate::scene::annotative::object_scale_memberships(
            doc,
            entity.common().handle,
        );
        // The scale the object is shown at: the current one when
        // the object has it, else its default representation's.
        let assigned_scales =
            crate::scene::annotative::active_object_context_for_scale(
                doc,
                entity.common().handle,
                None,
            )
            .and_then(|context| {
                memberships
                    .iter()
                    .find(|(_, scale)| *scale == context.scale)
                    .map(|(name, _)| name.clone())
            })
            .unwrap_or_else(|| doc.header.current_annotation_scale.clone());
        insert_row_after(
            sections,
            anno_field,
            crate::entities::common::ro_prop(
                t!("Annotative scale").as_ref(),
                "annotative_scale",
                assigned_scales,
            ),
        );
        // A block reference shows its definition's orientation.
        if let document::EntityType::Insert(insert) = entity {
            let (_, oriented) =
                crate::scene::block_metadata::annotation_flags(doc, &insert.block_name);
            insert_row_after(
                sections,
                "annotative_scale",
                crate::entities::common::ro_prop(
                    t!("Match orientation to layout").as_ref(),
                    "anno_po",
                    if oriented { t!("Yes") } else { t!("No") }.into_owned(),
                ),
            );
        }
    }

    /// An annotative hatch gives its pattern scale (and the spacing and
    /// pen width that follow it) on paper, as the reference does.
    fn annotative_hatch_rows(
        &self,
        i: usize,
        entity: &EntityType,
        annotation_scale_handle: Option<Handle>,
        sections: &mut [PropSection],
    ) {
        let doc = &self.tabs[i].scene.session.document;
        if let Some(per_paper) = self.tabs[i]
            .scene
            .annotative_hatch_model_per_paper(entity.common().handle)
        {
            let shown = crate::scene::annotative::entity_for_annotation_context(
                doc,
                entity,
                annotation_scale_handle,
            );
            if let document::EntityType::Hatch(hatch) = shown.as_ref() {
                let paper = hatch.pattern_scale / per_paper;
                for section in sections.iter_mut() {
                    for row in section.props.iter_mut() {
                        let read_only = matches!(
                            row.value,
                            crate::scene::model::object::PropValue::ReadOnly(_)
                        );
                        match row.field {
                            "pattern_scale" | "spacing" => {
                                *row = crate::entities::common::num_prop(
                                    &row.label.clone(),
                                    row.field,
                                    paper,
                                    !read_only,
                                );
                            }
                            "iso_pen_width" if read_only => {
                                row.value = crate::scene::model::object::PropValue::ReadOnly(
                                    format!("{paper:.2} mm"),
                                );
                            }
                            "iso_pen_width" => {
                                *row = crate::entities::common::num_prop(
                                    &row.label.clone(),
                                    row.field,
                                    paper,
                                    true,
                                );
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
    }

    /// Single-line text height rows depend on both the
    /// justification and the active annotation scale. Aligned
    /// text derives its paper height from the two endpoints,
    /// while annotative text exposes that paper height and a
    /// separate calculated model height.
    fn annotative_text_rows(
        &self,
        i: usize,
        entity: &EntityType,
        annotation_scale_handle: Option<Handle>,
        sections: &mut [PropSection],
    ) {
        let doc = &self.tabs[i].scene.session.document;
        if let Some(factor) = self.tabs[i]
            .scene
            .annotative_text_height_factor(entity.common().handle)
        {
            // Annotative text stores the model height of its default scale;
            // the Height row edits the paper height at the displayed scale.
            let (stored, model_factor, aligned) = match entity {
                document::EntityType::Text(text) => {
                    let aligned = matches!(
                        text.horizontal_alignment,
                        document::entities::TextHorizontalAlignment::Aligned
                    );
                    let stored = if aligned {
                        crate::entities::text::text_run_placement_at_scale(text, doc, 1.0).height
                            as f64
                    } else {
                        text.height
                    };
                    (stored, factor, aligned)
                }
                document::EntityType::MText(text) => (text.height, factor, false),
                document::EntityType::AttributeDefinition(attribute) => {
                    (attribute.height, factor, false)
                }
                _ => unreachable!("annotative_text_height_factor is text-only"),
            };
            let ratio = crate::scene::annotative::text_context_ratio(
                doc,
                entity.common().handle,
                annotation_scale_handle,
            )
            .unwrap_or(1.0);
            let paper_height = stored / model_factor;
            // An attribute definition's height row has a field of its own.
            let height_field = if matches!(entity, document::EntityType::AttributeDefinition(_)) {
                "att_h"
            } else {
                "height"
            };
            for section in sections.iter_mut() {
                if let Some(row) = section
                    .props
                    .iter_mut()
                    .find(|row| row.field == height_field)
                {
                    let fixed_tooltip = match &row.value {
                        crate::scene::model::object::PropValue::ReadOnlyWithTooltip {
                            tooltip,
                            ..
                        } => Some(tooltip.clone()),
                        _ => None,
                    };
                    let editable = !aligned
                        && !matches!(
                            row.value,
                            crate::scene::model::object::PropValue::ReadOnly(_)
                                | crate::scene::model::object::PropValue::ReadOnlyWithTooltip { .. }
                        );
                    *row = if let Some(tooltip) = fixed_tooltip {
                        crate::scene::model::object::Property {
                            label: t!("Paper text height").into_owned(),
                            field: height_field,
                            value: crate::scene::model::object::PropValue::ReadOnlyWithTooltip {
                                value: crate::entities::common::format_length(paper_height),
                                tooltip,
                            },
                        }
                    } else {
                        crate::entities::common::num_prop(
                            t!("Paper text height").as_ref(),
                            height_field,
                            paper_height,
                            editable,
                        )
                    };
                }
            }
            insert_row_after(
                sections,
                height_field,
                crate::entities::common::ro_prop(
                    t!("Model text height").as_ref(),
                    "model_text_height",
                    crate::entities::common::format_length(stored * ratio),
                ),
            );
            // Annotative multiline text shows its defined box twice, as on
            // paper (editable as the box is) and in the model (read-only).
            // Line space distance is measured on the model height (measured:
            // 16.6667 for 2.5 paper text at 1:4).
            if let document::EntityType::MText(text) = entity {
                for section in sections.iter_mut() {
                    if let Some(row) = section
                        .props
                        .iter_mut()
                        .find(|row| row.field == "line_space_distance")
                    {
                        *row = crate::entities::common::edit_prop(
                            &row.label.clone(),
                            "line_space_distance",
                            stored * ratio * 1.666_666_666_666_667 * text.line_spacing_factor,
                        );
                    }
                }
            }
            // The box is per representation: the shown scale's is the model
            // size, its paper size that over the scale's model-per-paper.
            let shown = crate::scene::annotative::entity_for_annotation_context(
                doc,
                entity,
                annotation_scale_handle,
            );
            if let document::EntityType::MText(text) = shown.as_ref() {
                Self::defined_box_rows(text, (model_factor * ratio).max(1.0e-12), sections);
            }
            // Text and multiline text: Match orientation to layout, the
            // AcadAnnoPO flag (an attribute definition has no such row).
            if !matches!(entity, document::EntityType::AttributeDefinition(_)) {
                let oriented = entity
                    .common()
                    .extended_data
                    .get_record("AcadAnnoPO")
                    .is_some();
                insert_row_after(
                    sections,
                    "model_text_height",
                    crate::scene::model::object::Property {
                        label: t!("Match orientation to layout").into_owned(),
                        field: "anno_po",
                        value: yes_no_choice(oriented),
                    },
                );
            }
        }
    }

    /// The defined box of annotative multiline text, on paper and in the model.
    fn defined_box_rows(
        text: &document::entities::MText,
        per_paper: f64,
        sections: &mut [PropSection],
    ) {
        let rows = [
            ("rect_w", "rect_w_model", text.rectangle_width, "Paper defined width", "Model defined width"),
            (
                "rect_h",
                "rect_h_model",
                text.rectangle_height.unwrap_or(0.0),
                "Paper defined height",
                "Model defined height",
            ),
        ];
        for (field, model_field, model, paper_label, model_label) in rows {
            for section in sections.iter_mut() {
                if let Some(row) = section.props.iter_mut().find(|row| row.field == field) {
                    let editable = !matches!(
                        row.value,
                        crate::scene::model::object::PropValue::ReadOnly(_)
                    );
                    *row = crate::entities::common::num_prop(
                        crate::t!(paper_label).as_ref(),
                        field,
                        model / per_paper,
                        editable,
                    );
                }
            }

            insert_row_after(
                sections,
                field,
                crate::entities::common::ro_prop(
                    crate::t!(model_label).as_ref(),
                    model_field,
                    crate::entities::common::format_length(model),
                ),
            );
        }
    }

    /// The name the panel gives the object.
    fn object_title(&self, i: usize, handle: Handle, entity: &EntityType) -> String {
        match entity {
            document::EntityType::Insert(ins) => {
                let is_xref = self.tabs[i]
                    .scene
                    .session.document
                    .block_records
                    .iter()
                    .find(|br| br.name == ins.block_name)
                    .map(|br| br.flags.is_xref || br.flags.is_xref_overlay)
                    .unwrap_or(false);
                if is_xref {
                    t!("External Reference").into_owned()
                } else {
                    entity_type_label(entity)
                }
            }
            document::EntityType::Surface(_)
                if matches!(
                    crate::scene::model::solid_history::primitive_property_operation(
                        &self.tabs[i].scene.session.document,
                        handle,
                    ),
                    Some(document::objects::SolidHistoryOperation::Extrusion(_))
                ) =>
            {
                format!("{} ({})", t!("Surface"), t!("Extrusion"))
            }
            // The reference names an angular dimension by its kind.
            document::EntityType::Dimension(dimension)
                if matches!(**dimension, document::entities::Dimension::Angular2Ln(_)) =>
            {
                t!("Angular Dimension").into_owned()
            }
            document::EntityType::Dimension(dimension)
                if matches!(**dimension, document::entities::Dimension::Angular3Pt(_)) =>
            {
                t!("3 Point Angular Dimension").into_owned()
            }
            document::EntityType::Underlay(underlay) => match underlay.underlay_type {
                document::entities::UnderlayType::Pdf => t!("PDF Underlay"),
                document::entities::UnderlayType::Dwf => t!("DWF Underlay"),
                document::entities::UnderlayType::Dgn => t!("DGN Underlay"),
            }
            .into_owned(),
            document::EntityType::Ole2Frame(_) => "OLE".to_string(),
            _ => entity_type_label(entity),
        }
    }

    /// The Plot style row: a choice of the named styles, or locked to the colour.
    fn plot_style_row(doc: &document::Document, entity: &EntityType, sections: &mut [PropSection]) {
        if !doc.header.plotstyle_mode {
            let common = entity.common();
            let options = plot_style_options(doc);
            let selected = plot_style_name(doc, common.plotstyle_flags, common.plotstyle_handle);
            for section in sections.iter_mut() {
                if let Some(row) = section.props.iter_mut().find(|p| p.field == "plot_style") {
                    row.value = crate::scene::model::object::PropValue::Choice {
                        selected: selected.clone(),
                        options: options.clone(),
                    };
                }
            }
        } else {
            set_row_value(sections, "plot_style", color_dependent_plot_style());
        }
    }

    /// Doc-dependent property rows: rows whose value lives on another object
    /// (a block record, an underlay definition, a dimension / multileader
    /// style) are left empty by the entity builders and resolved here, where
    /// the document is reachable.
    fn document_rows(
        &self,
        i: usize,
        handle: Handle,
        entity: &EntityType,
        text_style_names: &[String],
        prop_vertex: usize,
        sections: &mut Vec<PropSection>,
    ) {
        let doc = &self.tabs[i].scene.session.document;
        match entity {
            document::EntityType::Insert(ins) => {
                self.block_reference_rows(i, handle, ins, sections);
            }
            // Underlay: name, page, path and size from the definition.
            document::EntityType::Underlay(ul) => {
                use crate::entities::underlay as und;
                if let Some(def) = und::definition(ul, doc) {
                    set_row(sections, "ul_name", und::definition_display_name(def));
                    set_row(sections, "ul_page", und::page_of(def).to_string());
                    set_row(sections, "ul_path", und::display_path(&def.file_path));
                }
                if let Some((w, h)) = und::shown_size(ul, doc) {
                    set_row_value(
                        sections,
                        "ul_width",
                        crate::scene::model::object::PropValue::EditText(und::plain_number(w)),
                    );
                    set_row_value(
                        sections,
                        "ul_height",
                        crate::scene::model::object::PropValue::EditText(und::plain_number(h)),
                    );
                }
            }
            // Point cloud: the saved path from its definition; the unit of
            // its file against the drawing's.
            document::EntityType::Extended(extended) => {
                if let document::entities::ExtendedEntityData::PointCloudEx(data) = &extended.data {
                    if let Some(definition) =
                        crate::scene::model::point_cloud::definition(doc, data)
                    {
                        set_row(
                            sections,
                            "ext_pcx_path",
                            definition.source_filename.clone(),
                        );
                    }
                    let unit = crate::scene::model::point_cloud::resolve_source(doc, data)
                        .map_or(6, |path| crate::scene::model::point_cloud::unit(&path));
                    set_row(sections, "ext_pcx_unit", t!(insunits_name(unit)).into_owned());
                    let factor = insert_unit_scale(doc.header.insertion_units, unit).unwrap_or(1.0);
                    set_row(
                        sections,
                        "ext_pcx_unit_factor",
                        format_unit_factor(factor),
                    );
                }
            }
            document::EntityType::Leader(ld) => {
                Self::leader_style_rows(doc, ld, sections);
            }
            document::EntityType::Tolerance(tol) => {
                Self::tolerance_rows(doc, tol, text_style_names, sections);
            }
            // MultiLeader: max points + segment-angle constraints
            // are MLeaderStyle settings, not stored on the entity.
            document::EntityType::MultiLeader(ml) => {
                if ml
                    .text_style_handle
                    .and_then(|handle| doc.text_styles.iter().find(|style| style.handle == handle))
                    .is_some_and(|style| style.has_fixed_height())
                {
                    set_row_value(
                        sections,
                        "text_height",
                        PropValue::ReadOnly(crate::entities::common::format_length(
                            crate::entities::multileader::panel_text_height(ml),
                        )),
                    );
                }
                if let Some(sh) = ml.style_handle {
                    if let Some((mx, a1, a2)) = doc.objects.iter().find_map(|(h, o)| match o {
                        document::objects::ObjectType::MultiLeaderStyle(s) if *h == sh => Some((
                            s.max_leader_points,
                            s.first_segment_angle,
                            s.second_segment_angle,
                        )),
                        _ => None,
                    }) {
                        set_row(sections, "max_leader_points", mx.to_string());
                        set_row(sections, "first_segment_angle", format!("{a1:.4}"));
                        set_row(sections, "second_segment_angle", format!("{a2:.4}"));
                    }
                }
            }
            document::EntityType::Table(table) => {
                Self::table_rows(doc, table, prop_vertex, sections);
            }
            _ => {}
        }
    }

    /// A dynamic dimension shows only its constraint and text
    /// rotation, as the reference does.
    fn constraint_page(
        &self,
        i: usize,
        handle: Handle,
        entity: &EntityType,
        sections: Vec<PropSection>,
        title: String,
    ) -> (Vec<PropSection>, String) {
        match crate::scene::parametric_constraints::dynamic_dimension_constraint(
            &self.tabs[i].scene.session.parametric_constraints,
            handle,
        ) {
            Some((set, constraint)) => {
                let annotational = self.tabs[i].scene.dimension_is_annotational(handle);
                let sections = dynamic_dimension_sections(
                    &self.tabs[i].scene,
                    handle,
                    set,
                    constraint,
                    sections,
                );
                // An annotational constraint is an ordinary
                // dimension to the panel; the dynamic form is
                // named after its constraint.
                let title = if annotational {
                    title
                } else {
                    use document::entities::Dimension;
                    match crate::entities::dimension::as_dimension(entity) {
                        Some(Dimension::Aligned(_)) => t!("Aligned Dimensional Constraint"),
                        Some(Dimension::Angular2Ln(_)) => t!("Angular Dimension (Dynamic)"),
                        Some(Dimension::Angular3Pt(_)) => {
                            t!("3 Point Angular Dimension (Dynamic)")
                        }
                        Some(Dimension::Radius(_)) => t!("Radius Dimensional Constraint"),
                        Some(Dimension::Diameter(_)) => t!("Diameter Dimensional Constraint"),
                        _ => t!("Linear Dimensional Constraint"),
                    }
                    .into_owned()
                };
                (sections, title)
            }
            None => (sections, title),
        }
    }
}

/// Only the Information, General and Data sections, without a transparency.
fn parcel_sections(mut sections: Vec<PropSection>) -> Vec<PropSection> {
    let take = |sections: &mut Vec<crate::scene::model::object::PropSection>, title: &str| sections.iter().position(|s| s.title == title).map(|k| sections.remove(k));
    let information = take(&mut sections, t!("Information").as_ref());
    let data = take(&mut sections, t!("Data").as_ref());
    let mut general = (!sections.is_empty()).then(|| sections.remove(0));
    if let Some(g) = general.as_mut() {
        g.props.retain(|p| p.field != "transparency");
    }
    information.into_iter().chain(general).chain(data).collect()
}
