//! The mark on a viewport cell of the Layer Manager that shows something else
//! than the view template of the viewport.

use iced::{Element, Length};
use ocs_session::view_templates::Property;

use crate::ui::kit;
use crate::ui::message::Message;
use crate::ui::style::{chrome, kit_metrics as km};
use crate::{t, tf};

/// The words of the marks on a cell that shows `shown`; `None` without one.
fn exception_tip(exceptions: &[Property], shown: &[Property]) -> Option<String> {
    let names: Vec<String> = exceptions
        .iter()
        .filter(|property| shown.contains(property))
        .map(|property| {
            match property {
                Property::Frozen => t!("Freeze"),
                Property::Color => t!("Color"),
                Property::Linetype => t!("Linetype"),
                Property::Lineweight => t!("Lineweight"),
                Property::Transparency => t!("Transparency"),
            }
            .into_owned()
        })
        .collect();
    if names.is_empty() {
        return None;
    }
    let properties = names.join(", ");
    Some(tf!("Differs from the view template: {properties}").into_owned())
}

/// What the mark of a viewport's colour cell stands for. Outside the viewport
/// there are no lists for the linetype, lineweight and transparency, so the
/// colour cell speaks for them too.
pub(super) fn colour_cell_shows(active: bool) -> &'static [Property] {
    let look = &[
        Property::Color,
        Property::Linetype,
        Property::Lineweight,
        Property::Transparency,
    ];
    if active {
        &look[..1]
    } else {
        look
    }
}

/// `cell`, which shows the properties `shown`, with a dot in its corner and a
/// tip where one of them is among the `exceptions` of the viewport.
pub(super) fn marked<'a>(
    cell: impl Into<Element<'a, Message>>,
    exceptions: &[Property],
    shown: &[Property],
) -> Element<'a, Message> {
    let cell = cell.into();
    let Some(tip) = exception_tip(exceptions, shown) else {
        return cell;
    };
    let corner = iced::widget::container(kit::menu::dot(km::DIRTY_DOT, chrome::accent))
        .align_right(Length::Fill)
        .align_top(Length::Fill);
    kit::tooltip(
        iced::widget::stack![cell, corner],
        tip,
        kit::TipPosition::Top,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tip_names_only_what_the_cell_shows() {
        let exceptions = [Property::Frozen, Property::Color, Property::Lineweight];
        let look = [Property::Color, Property::Linetype, Property::Lineweight];
        assert_eq!(
            exception_tip(&exceptions, &look).as_deref(),
            Some("Differs from the view template: Color, Lineweight")
        );
        assert_eq!(
            exception_tip(&exceptions, &[Property::Frozen]).as_deref(),
            Some("Differs from the view template: Freeze")
        );
        assert_eq!(exception_tip(&exceptions, &[Property::Linetype]), None);
        assert_eq!(exception_tip(&[], &look), None);
    }

    #[test]
    fn every_exception_has_a_cell_in_and_out_of_the_viewport() {
        let outside = colour_cell_shows(false);
        for property in Property::ALL {
            let own_cell = property == Property::Frozen;
            assert_ne!(outside.contains(&property), own_cell, "{property:?}");
        }
        assert_eq!(colour_cell_shows(true), [Property::Color]);
    }

    /// The dot lies over the cell, which must still take the click.
    #[test]
    fn a_marked_cell_keeps_its_size_and_its_click() {
        let cell = || {
            iced::widget::button("Cell")
                .width(80)
                .height(20)
                .on_press(Message::Noop)
        };
        let bounds = |exceptions: &[Property]| {
            let marked = marked(cell(), exceptions, &[Property::Color]);
            let mut ui = iced_test::simulator(marked);
            let text = ui.find("Cell").unwrap().bounds();
            // In the corner, where the dot is.
            ui.point_at(iced::Point::new(77.0, 3.0));
            let _ = ui.simulate(iced_test::simulator::click());
            (text, ui.into_messages().count())
        };
        assert_eq!(bounds(&[Property::Color]), bounds(&[]));
        assert_eq!(bounds(&[Property::Color]).1, 1);
    }
}
