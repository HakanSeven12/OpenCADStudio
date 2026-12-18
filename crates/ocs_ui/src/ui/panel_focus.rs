//! Tab in a panel: the panel's content has a widget id of its own, so the
//! focus step stays in it (as in a dialog, see `modal::dialog_focus_step`),
//! and a press anywhere in it tells the app which panel Tab goes to.

use crate::ui::dock::{DockMsg, PanelId};
use crate::ui::message::Message;
use iced::advanced::widget::operation::{Focusable, Outcome};
use iced::advanced::widget::Operation;
use iced::widget::Id;
use iced::{Element, Rectangle};

/// Where the keyboard focus is when Tab is pressed for a panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelFocus {
    /// In a control of the panel.
    Inside,
    /// In another widget, such as the command line.
    Elsewhere,
    /// No widget has it.
    Nowhere,
}

/// The widget id of the content of `panel`, where Tab steps.
pub fn panel_focus_id(panel: PanelId) -> Id {
    Id::from(format!("panel-focus-{panel:?}"))
}

/// `content` of `panel`, in the container that Tab steps in.
pub fn panel_scope<'a>(panel: PanelId, content: Element<'a, Message>) -> Element<'a, Message> {
    crate::ui::kit::press_first(
        iced::widget::container(content).id(panel_focus_id(panel)),
        iced::mouse::Button::Left,
        Message::Dock(DockMsg::PanelPressed(panel)),
    )
}

/// Asks the widgets where the keyboard focus is, seen from `panel`.
pub fn find_focus(panel: PanelId) -> iced::Task<PanelFocus> {
    iced::advanced::widget::operate(FindFocus {
        panel: panel_focus_id(panel),
        entering: false,
        inside: false,
        focus: PanelFocus::Nowhere,
    })
}

/// The walk behind [`find_focus`].
struct FindFocus {
    panel: Id,
    /// The container just announced is the panel's; its `traverse` follows.
    entering: bool,
    inside: bool,
    focus: PanelFocus,
}

impl Operation<PanelFocus> for FindFocus {
    fn container(&mut self, id: Option<&Id>, _bounds: Rectangle) {
        self.entering = id == Some(&self.panel);
    }

    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<PanelFocus>)) {
        let was_inside = self.inside;
        self.inside |= std::mem::take(&mut self.entering);
        operate(self);
        self.inside = was_inside;
    }

    fn focusable(&mut self, _id: Option<&Id>, _bounds: Rectangle, state: &mut dyn Focusable) {
        // Each window has a focus of its own: the panel's field counts first.
        if state.is_focused() && self.focus != PanelFocus::Inside {
            self.focus = if self.inside {
                PanelFocus::Inside
            } else {
                PanelFocus::Elsewhere
            };
        }
    }

    fn finish(&self) -> Outcome<PanelFocus> {
        Outcome::Some(self.focus)
    }
}
