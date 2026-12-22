//! View direction status menu: names the direction the current view looks
//! from (Top, SW Isometric, … or Custom) and offers the standard views (#4952).

use iced::widget::{button, row, text};
use iced::{Element, Fill};

use crate::t;
use crate::ui::message::Message;
use crate::ui::statusbar::status_menu::Entry;

/// The standard views: label, direction from the target to the eye, and the
/// `-VIEW` option that sets it.
const VIEWS: &[(&str, [f32; 3], &str)] = &[
    ("Top", [0.0, 0.0, 1.0], "TOP"),
    ("Bottom", [0.0, 0.0, -1.0], "BOTTOM"),
    ("Left", [-1.0, 0.0, 0.0], "LEFT"),
    ("Right", [1.0, 0.0, 0.0], "RIGHT"),
    ("Front", [0.0, -1.0, 0.0], "FRONT"),
    ("Back", [0.0, 1.0, 0.0], "BACK"),
    ("SW Isometric", [-1.0, -1.0, 1.0], "SWISO"),
    ("SE Isometric", [1.0, -1.0, 1.0], "SEISO"),
    ("NE Isometric", [1.0, 1.0, 1.0], "NEISO"),
    ("NW Isometric", [-1.0, 1.0, 1.0], "NWISO"),
];

/// The standard view `eye_dir` (target → eye, world axes) looks from, or
/// "Custom" for any other direction.
pub fn label_for(eye_dir: glam::Vec3) -> &'static str {
    let eye = eye_dir.normalize_or_zero();
    VIEWS
        .iter()
        .find(|(_, dir, _)| glam::Vec3::from_array(*dir).normalize().dot(eye) > 0.9999)
        .map_or("Custom", |(label, _, _)| label)
}

/// A view's name in the interface language. The six orthographic views
/// have names of their own: "Top" or "Back" alone also names a margin, a
/// justification or a button, which a language may word differently.
pub fn view_name(label: &str) -> String {
    match label {
        "Top" => crate::tr!("menu-labels", "view-top"),
        "Bottom" => crate::tr!("menu-labels", "view-bottom"),
        "Left" => crate::tr!("menu-labels", "view-left"),
        "Right" => crate::tr!("menu-labels", "view-right"),
        "Front" => crate::tr!("menu-labels", "view-front"),
        "Back" => crate::tr!("menu-labels", "view-back"),
        _ => t!(label).into_owned(),
    }
}

/// A ribbon or menu tool's label in the interface language: the view
/// tools (`VIEW_TOP`, `-VIEW TOP`) name their view as a view.
pub fn tool_label(id: &str, label: &'static str) -> std::borrow::Cow<'static, str> {
    let view = id.starts_with("VIEW_") || id.to_ascii_uppercase().starts_with("-VIEW ");
    if view {
        std::borrow::Cow::Owned(view_name(label))
    } else {
        t!(label)
    }
}

pub fn menu_entries(current: &str) -> Vec<Entry<'static>> {
    let mut entries = Vec::new();
    for (i, &(label, _, option)) in VIEWS.iter().enumerate() {
        // The six orthographic views, then the four isometric ones (#5306).
        if i == 6 {
            entries.push(Entry::divider());
        }
        entries.push(Entry::close(menu_row(
            label,
            label == current,
            format!("-VIEW {option}"),
        )));
    }
    entries.push(Entry::divider());
    // Unchecked check cell: the text lines up with the views' (#5306).
    entries.push(Entry::close(menu_row("Named Views...", false, "VIEW".into())));
    entries
}

fn menu_row(label: &'static str, checked: bool, command: String) -> Element<'static, Message> {
    let content = row![
        crate::ui::icons::themed_check_cell(checked),
        text(view_name(label)).size(11),
    ]
    .spacing(6)
    .align_y(iced::Center);
    button(content)
        .on_press(Message::Command(command))
        .style(button::subtle)
        .width(Fill)
        .padding([4, 10])
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standard_directions_are_named_and_others_are_custom() {
        assert_eq!(label_for(glam::Vec3::Z), "Top");
        assert_eq!(label_for(glam::Vec3::new(-2.0, -2.0, 2.0)), "SW Isometric");
        assert_eq!(label_for(glam::Vec3::new(0.0, -1.0, 0.0)), "Front");
        assert_eq!(label_for(glam::Vec3::new(0.3, -1.0, 0.2)), "Custom");
    }
}
