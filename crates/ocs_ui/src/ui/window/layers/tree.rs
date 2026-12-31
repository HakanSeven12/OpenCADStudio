//! The filter tree beside the table, its lines' menu and the wide footer.

use super::*;
use iced::widget::column;

impl LayerPanel {
    /// The filter tree beside the table on a wide pallet: flat lines, the
    /// chosen one in the selection colour, each with its layer count.
    pub(super) fn tree(&self) -> Element<'_, Message> {
        let mut list = column![].spacing(0);
        let xrefs = self.xref_counts();
        let highlighted: rustc_hash::FxHashSet<_> = self.eye_layers
            .iter()
            .map(|name| name.to_ascii_lowercase())
            .collect();
        for line in self.tree_rows_with(&xrefs) {
            let (depth, toggle, icon, label, count, chosen, on_press) = match &line {
                TreeRow::Section(section, depth) => {
                    let (count, chosen, on_press) = if *section == TreeSection::All {
                        (
                            Some(self.layers.len()),
                            self.view == TreeNode::All,
                            Message::Layer(LayerMsg::Show(TreeNode::All)),
                        )
                    } else {
                        (None, false, Message::Layer(LayerMsg::TreeSection(*section)))
                    };
                    let icon = match section {
                        TreeSection::Groups => Some(crate::ui::icons::FOLDER_OPEN),
                        TreeSection::Filters => Some(crate::ui::icons::ST_FILTER),
                        TreeSection::Xrefs => Some(crate::ui::icons::DOC),
                        TreeSection::All => None,
                    };
                    (
                        *depth,
                        Some(*section),
                        icon,
                        section.label(),
                        count,
                        chosen,
                        on_press,
                    )
                }
                TreeRow::Node(node, depth) => {
                    let icon = match node {
                        TreeNode::Group(_) => Some(crate::ui::icons::FOLDER_OPEN),
                        TreeNode::Filter(_) => Some(crate::ui::icons::ST_FILTER),
                        TreeNode::Xref(_) => Some(crate::ui::icons::DOC),
                        _ => None,
                    };
                    (
                        *depth,
                        None,
                        icon,
                        node.label(),
                        Some(self.tree_count(node, &xrefs)),
                        self.view == *node,
                        Message::Layer(LayerMsg::Show(node.clone())),
                    )
                }
            };
            // The open/close arrow, a button of its own: on "All" the label
            // shows the node.
            let arrow = self.tree_arrow(toggle);
            let icon: Element<'_, Message> = match icon {
                Some(bytes) => container(crate::ui::icons::themed_secondary(bytes, km::ROW_ICON))
                    .padding(Padding::ZERO.right(km::TOOL_GAP))
                    .into(),
                None => iced::widget::Space::new().width(0).into(),
            };
            let no_selection = matches!(&line, TreeRow::Node(TreeNode::Selected, _))
                && self.selected_object_layers.is_empty();
            let member_count = count;
            let count: Element<'_, Message> = match member_count {
                _ if no_selection => text("—")
                    .size(ui_text::UI)
                    .line_height(ui_line())
                    .style(muted_style)
                    .into(),
                Some(n) => text(n.to_string())
                    .size(ui_text::UI)
                    .line_height(ui_line())
                    .style(move |theme: &Theme| text::Style {
                        color: Some(if chosen {
                            chrome::text(theme)
                        } else {
                            crate::ui::style::readable::muted_text(theme)
                        }),
                    })
                    .into(),
                None => iced::widget::Space::new().width(0).into(),
            };
            let label = text(label)
                .size(ui_text::UI)
                .line_height(ui_line())
                .wrapping(iced::widget::text::Wrapping::None)
                .width(Fill);
            let label = if no_selection {
                label.style(muted_style)
            } else {
                label
            };
            let entry = button(
                row![label, count]
                    .spacing(km::TOOL_GAP)
                    .align_y(iced::Center)
                    .height(Length::Fill),
            )
            .on_press(on_press)
            .style(move |theme: &Theme, status| tree_line_style(theme, status, chosen))
            .padding(Padding::ZERO.left(km::CELL_PAD_X).right(km::CELL_PAD_X))
            .height(km::ROW_H)
            .width(Fill);
            let entry = self.tree_entry(&line, entry);
            // The node's eye: all its layers' objects lit in the drawing.
            let eye = self.tree_eye(&line, member_count, &highlighted);
            list = list.push(
                row![
                    iced::widget::Space::new().width(f32::from(depth) * km::INDENT),
                    arrow,
                    icon,
                    entry,
                    eye
                ]
                .height(km::ROW_H)
                .align_y(iced::Center),
            );
        }
        container(kit::scroll_area(list))
            .width(Length::Fixed(TREE_W))
            .height(Length::Fill)
            .padding(Padding::ZERO.left(km::GRID_INSET_L).top(km::TOOL_GAP))
            .into()
    }

    fn tree_arrow(&self, toggle: Option<TreeSection>) -> Element<'_, Message> {
        match toggle {
            Some(section) => button(
                container(if self.section_open(section) {
                    crate::ui::icons::themed_arrow_down(km::CARET)
                } else {
                    crate::ui::icons::themed_arrow_right(km::CARET)
                })
                .center(Length::Fill),
            )
            .on_press(Message::Layer(LayerMsg::TreeSection(section)))
            .style(button::text)
            .padding(0)
            .width(km::INDENT)
            .height(km::ROW_H)
            .into(),
            None => iced::widget::Space::new().width(km::INDENT).into(),
        }
    }

    /// The line itself: its menu and drop target, or the field of a rename.
    fn tree_entry<'a>(
        &'a self,
        line: &TreeRow,
        entry: iced::widget::Button<'a, Message>,
    ) -> Element<'a, Message> {
        match line {
            // Renaming in place: a field instead of the line.
            TreeRow::Node(node, _)
                if self.tree_rename.as_ref().is_some_and(|(n, _)| n == node) =>
            {
                let typed = self.tree_rename.as_ref().map_or("", |(_, t)| t.as_str());
                text_input("", typed)
                    .id(tree_rename_input_id())
                    .on_input(|v0| Message::Layer(LayerMsg::TreeRenameEdit(v0)))
                    .on_submit(Message::Layer(LayerMsg::TreeRenameCommit))
                    .size(ui_text::UI)
                    .line_height(ui_line())
                    .padding(kit::FIELD_PAD)
                    .width(Fill)
                    .style(kit::field_style)
                    .into()
            }
            TreeRow::Node(node, _) => {
                let menu_node = node.clone();
                let entry = iced_aw::ContextMenu::new(entry, move || tree_menu(&menu_node));
                let mut area = mouse_area(entry);
                if let TreeNode::Group(group) = node {
                    // Dragged rows drop onto a group (#2610).
                    area = area
                        .on_enter(Message::Layer(LayerMsg::DragOver(Some(group.clone()))))
                        .on_exit(Message::Layer(LayerMsg::DragOver(None)))
                        .on_release(Message::Layer(LayerMsg::Drop(group.clone())));
                }
                if matches!(node, TreeNode::Group(_) | TreeNode::Filter(_)) {
                    area = area.on_double_click(Message::Layer(LayerMsg::TreeAction(
                        node.clone(),
                        TreeAction::Rename,
                    )));
                }
                let dropping = matches!(node, TreeNode::Group(g)
                    if self.dragging && self.drag_over.as_deref() == Some(g.as_str()));
                container(area)
                    .style(move |theme: &Theme| container::Style {
                        border: Border {
                            color: if dropping {
                                chrome::accent(theme)
                            } else {
                                Color::TRANSPARENT
                            },
                            width: km::line(),
                            radius: 0.0.into(),
                        },
                        ..Default::default()
                    })
                    .into()
            }
            TreeRow::Section(..) => entry.into(),
        }
    }

    fn tree_eye<'a>(
        &'a self,
        line: &TreeRow,
        member_count: Option<usize>,
        highlighted: &rustc_hash::FxHashSet<String>,
    ) -> Element<'a, Message> {
        match line {
            TreeRow::Node(node, _) if self.tree_rename.is_none() => {
                let on = member_count.is_some_and(|n| n > 0 && n <= highlighted.len()) && {
                    let matches = self.node_predicate(node);
                    self.layers.iter().filter(|layer| matches(layer))
                        .all(|layer| highlighted.contains(&layer.name.to_ascii_lowercase()))
                };
                let eye = button(if on {
                    crate::ui::icons::themed_primary(crate::ui::icons::EYE, km::BAR_ICON)
                } else {
                    crate::ui::icons::themed_secondary(crate::ui::icons::EYE, km::BAR_ICON)
                })
                .on_press(Message::Layer(LayerMsg::NodeEye(node.clone())))
                .focusable(false)
                .style(button::text)
                .padding((km::BAR_BUTTON - km::BAR_ICON) / 2.0);
                // Shown while on, or under the pointer: the tree stays
                // quiet as in the mockup.
                if on {
                    eye.into()
                } else {
                    iced::widget::hover(
                        iced::widget::Space::new()
                            .width(km::BAR_BUTTON)
                            .height(km::BAR_BUTTON),
                        eye,
                    )
                }
            }
            _ => iced::widget::Space::new().width(km::BAR_BUTTON).into(),
        }
    }

    /// Under the table: invert the node, what the eyes light, the current
    /// layer and the node shown with its counts.
    pub(super) fn tree_footer(&self, shown: usize, selected: usize) -> Element<'_, Message> {
        let ribbon_follows = self.ribbon_follows;
        let node = match &self.view {
            TreeNode::Group(name) => crate::tf!("Group “{}”", name).into_owned(),
            TreeNode::Filter(name) => crate::tf!("Filter “{}”", name).into_owned(),
            other => other.label(),
        };
        let mut summary = format!(
            "{} · {}",
            node,
            crate::tf!("{} of {} layers shown", shown, self.layers.len())
        );
        if selected > 0 {
            summary.push_str(" · ");
            summary.push_str(&crate::tf!("{} selected", selected));
        }
        let lit: Element<'_, Message> = if self.eye_layers.is_empty() {
            iced::widget::Space::new().width(0).into()
        } else {
            row![
                crate::ui::icons::themed(crate::ui::icons::EYE, km::BAR_ICON),
                text(crate::tf!(
                    "Highlighting {} objects of {}. Selection unchanged.",
                    self.highlighted,
                    self.eye_layers.join(", ")
                ))
                .size(ui_text::UI)
                .line_height(ui_line()),
            ]
            .spacing(km::TOOL_GAP)
            .align_y(iced::Center)
            .into()
        };
        kit::footer(
            row![
                checkbox(self.invert)
                    .label(t!("Invert filter"))
                    .text_size(ui_text::UI)
                    .size(km::CHECK)
                    .on_toggle(|v0| Message::Layer(LayerMsg::Invert(v0))),
                lit,
                iced::widget::Space::new().width(Length::Fill),
                checkbox(ribbon_follows)
                    .label(t!("Ribbon list follows the tree"))
                    .text_size(ui_text::UI)
                    .size(km::CHECK)
                    .on_toggle(|v0| Message::Layer(LayerMsg::RibbonFollows(v0))),
                text(format!("{}:", t!("Current layer")))
                    .size(ui_text::UI)
                    .line_height(ui_line())
                    .style(muted_style),
                text(self.current_layer.as_str())
                    .size(ui_text::UI)
                    .line_height(ui_line()),
                text(summary)
                    .size(ui_text::UI)
                    .line_height(ui_line())
                    .style(muted_style),
            ]
            .spacing(km::GRID_INSET_L)
            .align_y(iced::Center),
        )
    }
}

/// A tree line: flat, the chosen one in the selection colour, a light
/// hover.
fn tree_line_style(theme: &Theme, status: button::Status, chosen: bool) -> button::Style {
    let pair = if chosen {
        Some((chrome::row_selected(theme), chrome::text(theme)))
    } else if matches!(status, button::Status::Hovered) {
        Some((chrome::hover(theme), chrome::text(theme)))
    } else {
        None
    };
    button::Style {
        background: pair.map(|p| Background::Color(p.0)),
        text_color: pair.map_or(chrome::text(theme), |p| p.1),
        ..Default::default()
    }
}

/// A filter tree node's right-click menu: one level (#2610).
fn tree_menu(node: &TreeNode) -> Element<'static, Message> {
    let entry = |label: Cow<'static, str>, action: TreeAction| {
        Item::new(label, Message::Layer(LayerMsg::TreeAction(node.clone(), action)))
    };
    let mut items: Vec<Item> = Vec::new();
    match node {
        TreeNode::Filter(_) => {
            items.push(entry(t!("Edit…"), TreeAction::Edit));
            items.push(entry(t!("Rename"), TreeAction::Rename).shortcut("F2"));
            items.push(entry(t!("Delete"), TreeAction::Delete));
            items.push(Item::Separator);
        }
        TreeNode::Group(_) => {
            items.push(entry(t!("Rename"), TreeAction::Rename).shortcut("F2"));
            items.push(entry(
                crate::tr!("layer-groups", "delete").into(),
                TreeAction::Delete,
            ));
            items.push(Item::Separator);
        }
        TreeNode::Unused => {
            items.push(entry(t!("Delete with Purge…"), TreeAction::Purge));
            items.push(Item::Separator);
        }
        _ => {}
    }
    items.extend([
        entry(t!("Turn all on"), TreeAction::On),
        entry(t!("Turn all off"), TreeAction::Off),
        entry(t!("Freeze all"), TreeAction::Freeze),
        entry(t!("Thaw all"), TreeAction::Thaw),
        entry(t!("Lock all"), TreeAction::Lock),
        entry(t!("Unlock all"), TreeAction::Unlock),
    ]);
    menu::view(items)
}
