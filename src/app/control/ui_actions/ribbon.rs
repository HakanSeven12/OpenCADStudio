//! The ribbon, its customization, key tips and plugin windows.

use super::*;
use crate::ui::messages::{PanelsMsg, PluginMsg};

impl OpenCADStudio {
    /// The step of the action `name`, or `None` when it is not one of these.
    pub(super) fn ui_ribbon_action(&mut self, name: &str, req: &Value) -> Result<Option<UiStep>, Value> {
        let msg = match name {
            // The Plugin Manager's Install button for `owner/repo`.
            "plugin_install" => Message::Plugin(PluginMsg::Install(string(req, "value")?.to_string())),
            // The Plugin Manager's search box.
            "plugin_search" => Message::Plugin(PluginMsg::SearchInput(string(req, "value")?.to_string())),
            // The Customize window on the ribbon's panels, the panel of the
            // user's tab on show picked (as Customize… on the ribbon).
            "customize_ribbon" => {
                return Ok(Some(UiStep::Done(self.update(Message::Ribbon(
                    crate::ui::ribbon::RibbonMsg::CustomizeOpen,
                )))));
            }
            "cui_set" => {
                self.control_cui_set(req)?;
                return Ok(Some(UiStep::Done(Task::none())));
            }
            "customize_toolbar" => return self.ui_customize_toolbar(req).map(Some),
            // Bring a ribbon tab forward by module id.
            "ribbon_tab" => {
                let id = string(req, "value")?;
                match self.ribbon.tab_on_row(id) {
                    Some(true) => self.ribbon.select_by_id(id),
                    Some(false) => {
                        return Err(failure(
                            "tab_hidden",
                            "The ribbon tab does not show in this workspace or for this selection",
                        ));
                    }
                    None => return Err(failure("no_tab", "No such ribbon tab")),
                };
                return Ok(Some(UiStep::Done(Task::none())));
            }
            "ribbon_dropdown" => Message::Panels(PanelsMsg::ToggleRibbonDropdown(string(req, "value")?.into())),
            "plugin_dialog" => return self.ui_plugin_dialog(req).map(Some),
            "ribbon_press" => self.ui_ribbon_press(req)?,
            "keytips" => return self.ui_keytips(req).map(Some),
            _ => return Ok(None),
        };
        Ok(Some(UiStep::Send(Box::new(msg))))
    }

    fn ui_customize_toolbar(&mut self, req: &Value) -> Result<UiStep, Value> {
        let alias = string(req, "value")?.to_string();
        if self.cui.resolved().toolbar(&alias).is_none() {
            return Err(failure("no_toolbar", "No such toolbar"));
        }
        let task = self.open_customize(Some(alias.clone()));
        let item = req.get("item").and_then(Value::as_u64).map(|i| i as usize);
        if let (Some(state), Some(index)) = (self.cui_editor.as_mut(), item) {
            state.item = Some(index);
            let key = crate::ui::window::cui_editor::flyout_fold_key(&alias, index);
            state.open.insert(key);
        }
        Ok(UiStep::Done(task))
    }

    /// The open plugin dialog, one change per call: `<control id>=<value>`
    /// (the text of a text, number, password, date, file or folder
    /// field; `1`/`0` for a checkbox; an option's text or index for a
    /// choice, radio group or list box; a number for a slider; `r,g,b`
    /// for a colour), `button=<id>`, `submit` or `cancel`. A list row
    /// takes `click=<id>`, `button=<id>` and `1`/`0` for its mark. The
    /// `state` read lists its rows and values under `plugin_dialog`.
    fn ui_plugin_dialog(&mut self, req: &Value) -> Result<UiStep, Value> {
        use crate::ui::window::plugin_dialog::PluginDialogMsg as D;
        use ocs_plugin_api::dialog::{DialogControl as C, DialogValue};
        fn find<'a>(controls: &'a [C], id: &str) -> Option<&'a C> {
            controls.iter().find_map(|control| match control {
                C::Fields { controls, .. }
                | C::Row { controls, .. }
                | C::Column { controls, .. }
                | C::Sized { controls, .. }
                | C::Scroll { controls, .. }
                | C::Tabs { pages: controls, .. }
                | C::Popup { controls, .. }
                    if control.id() != Some(id) =>
                {
                    find(controls, id)
                }
                _ => (control.id() == Some(id)).then_some(control),
            })
        }
        if !self.focus_dialog(crate::app::ModalKind::PluginDialog) {
            return Err(failure("no_dialog", "No plugin dialog is open"));
        }
        let spec = string(req, "value")?;
        let invalid = || failure("invalid_value", spec);
        let state = self
            .plugins
            .plugin_dialog_state
            .as_ref()
            .ok_or_else(|| failure("no_dialog", "No plugin dialog is open"))?;
        Ok(UiStep::Send(Box::new(Message::PluginDialog(match spec {
            "submit" => D::Submit,
            "cancel" => D::Cancel,
            _ => {
                let (key, value) = spec.split_once('=').ok_or_else(invalid)?;
                let named =
                    |id: &str| state.def.rows.iter().find_map(|row| find(&row.controls, id));
                let button = key == "button";
                let click = key == "click" && named(key).is_none();
                let id = if button || click { value } else { key };
                let control = named(id)
                    .ok_or_else(|| failure("no_control", format!("The dialog has no control {id}")))?;
                let index = |options: &[String]| {
                    options
                        .iter()
                        .position(|option| option == value)
                        .or_else(|| value.parse().ok().filter(|i| *i < options.len()))
                        .ok_or_else(invalid)
                };
                let id = id.to_owned();
                match control {
                    C::Button { action, .. }
                    | C::StyledButton { action, .. }
                    | C::ImageButton { action, .. }
                        if button =>
                    {
                        D::ButtonClick(id, action.clone())
                    }
                    C::ListRow { .. } if click => D::ButtonClick(id, None),
                    C::ListRow { button: Some(_), .. } if button => {
                        D::ControlEvent(id, "button".to_string(), None)
                    }
                    _ if button || click => return Err(invalid()),
                    C::Checkbox { .. } | C::Popup { .. } | C::ListRow { mark: Some(_), .. } => {
                        let on = match value {
                            "1" | "true" => true,
                            "0" | "false" => false,
                            _ => return Err(invalid()),
                        };
                        if matches!(control, C::ListRow { .. }) {
                            D::RowMark(id, on)
                        } else {
                            D::BoolToggle(id, on)
                        }
                    }
                    C::Choice { options, .. }
                    | C::RadioGroup { options, .. }
                    | C::Tabs {
                        labels: options, ..
                    } => D::ChoiceSelect(id, index(options.as_slice())?),
                    C::ListBox { options, .. } => D::ListSelect(id, index(options.as_slice())?),
                    C::Slider { .. } => {
                        D::SliderChange(id, value.parse().map_err(|_| invalid())?)
                    }
                    C::Color { .. } => {
                        let rgb: Vec<u8> =
                            value.split(',').filter_map(|v| v.trim().parse().ok()).collect();
                        D::ColorChange(id, rgb.try_into().map_err(|_| invalid())?)
                    }
                    C::FilePicker { .. } | C::FolderPicker { .. } => {
                        D::FileTextChange(id, value.to_owned())
                    }
                    C::Text { .. } | C::Number { .. } | C::Password { .. } | C::Date { .. } => {
                        D::TextChange(id, value.to_owned())
                    }
                    C::Sketch { .. } | C::Svg { .. } => {
                        let events = state
                            .pointer_use(&id)
                            .and_then(|on| preview_events(on, value))
                            .ok_or_else(invalid)?;
                        let send = |(action, points): (&str, _)| {
                            let points = Some(DialogValue::PreviewPoints(points));
                            let event =
                                D::ControlEvent(id.clone(), action.to_owned(), points);
                            self.update(Message::PluginDialog(event))
                        };
                        let tasks: Vec<_> = events.into_iter().map(send).collect();
                        return Ok(UiStep::Done(Task::batch(tasks)));
                    }
                    _ => return Err(invalid()),
                }
            }
        }))))
    }

    fn ui_ribbon_press(&mut self, req: &Value) -> Result<Message, Value> {
        let spec = string(req, "value")?;
        let (tab, button) = spec
            .split_once('/')
            .ok_or_else(|| failure("invalid_value", "Use <tab>/<button>"))?;
        self.ribbon
            .press_message(tab, button)
            .ok_or_else(|| failure("no_button", "No such button on that ribbon tab"))
    }

    /// Ribbon key tips: `show`, `alt` (a lone Alt), `type:<codes>`, `enter`,
    /// `esc` or `hide`. Read them back with the `keytips` read operation.
    fn ui_keytips(&mut self, req: &Value) -> Result<UiStep, Value> {
        use crate::ui::ribbon::KeyTipInput as K;
        let value = string(req, "value")?;
        let inputs: Vec<K> = match value {
            "show" => vec![K::Open { refocus: false }],
            "alt" => vec![K::AltTap],
            "esc" => vec![K::Escape],
            "hide" => vec![K::Hide],
            "enter" => vec![K::Enter],
            _ => match value.strip_prefix("type:") {
                Some(codes) if !codes.is_empty() => codes
                    .chars()
                    .map(|ch| K::Char(ch.to_uppercase().collect()))
                    .collect(),
                _ => {
                    return Err(failure(
                        "invalid_value",
                        "Use show, alt, type:<codes>, enter, esc or hide",
                    ))
                }
            },
        };
        let tasks: Vec<_> = inputs
            .into_iter()
            .map(|input| self.on_keytip(input))
            .collect();
        Ok(UiStep::Done(Task::batch(tasks)))
    }
}

/// An action of a preview and its points.
type PreviewEvent = (&'static str, Vec<[f32; 2]>);

/// What a preview that reports `on` tells of the click `x,y` or the drag
/// `x,y>x,y`.
fn preview_events(on: ocs_plugin_api::dialog::PointerUse, text: &str) -> Option<Vec<PreviewEvent>> {
    use ocs_plugin_api::dialog::PointerUse;
    let point = |text: &str| {
        let (x, y) = text.split_once(',')?;
        let number = |text: &str| text.trim().parse().ok().filter(|v: &f32| v.is_finite());
        Some([number(x)?, number(y)?])
    };
    let Some((from, to)) = text.split_once('>') else {
        return Some(vec![("click", vec![point(text)?])]);
    };
    let points = vec![point(from)?, point(to)?];
    match on {
        PointerUse::Click => None,
        PointerUse::Drag => Some(vec![("drop", points)]),
        PointerUse::Live => Some(vec![("drag", points.clone()), ("drop", points)]),
    }
}
