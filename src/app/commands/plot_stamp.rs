//! `PLOTSTAMP`: what the plot stamp says, and where it stands (#6447).
//! `-PLOTSTAMP` sets the same on the command line.

use super::*;
use crate::app::tool_form::{FormRead, FormValues, ToolForm};
use crate::command::{PromptAnswers, PromptFlow, PromptStep, ScriptPromptCommand};
use crate::output::plot_stamp::StampSetup;
use ocs_plugin_api::dialog::{DialogControl, DialogDef, DialogRow};

/// The fields in the order the stamp says them: id, label.
const FIELDS: [(&str, &str); 8] = [
    ("program", "Program"),
    ("drawing", "Drawing name"),
    ("sheet", "Layout name"),
    ("login", "Login name"),
    ("date", "Date and time"),
    ("device", "Device name"),
    ("paper", "Paper size"),
    ("scale", "Plot scale"),
];
const CORNERS: [(&str, &str); 4] =
    [("Lower left", "BL"), ("Lower right", "BR"), ("Upper right", "TR"), ("Upper left", "TL")];

fn field<'a>(setup: &'a mut StampSetup, id: &str) -> Option<&'a mut bool> {
    Some(match id {
        "program" => &mut setup.program,
        "drawing" => &mut setup.drawing,
        "sheet" => &mut setup.sheet,
        "login" => &mut setup.login,
        "date" => &mut setup.date,
        "device" => &mut setup.device,
        "paper" => &mut setup.paper,
        "scale" => &mut setup.scale,
        _ => return None,
    })
}

fn number(id: &str, label: &str, default: f64, min: f64) -> DialogControl {
    DialogControl::Number {
        id: id.into(),
        label: crate::i18n::translate(label).into_owned(),
        default,
        min: Some(min),
        max: None,
        step: Some(0.5),
    }
}

impl OpenCADStudio {
    fn open_plot_stamp_window(&mut self) {
        let mut setup = self.plot_ui.plot_dialog.stamp_setup.clone();
        let on = self.plot_ui.plot_dialog.stamp;
        let check = |id: &str, label: &str, default: bool| DialogControl::Checkbox {
            id: id.into(),
            label: crate::i18n::translate(label).into_owned(),
            default,
        };
        let choice = |id: &str, label: &str, options: &[&str], default_index: usize| DialogControl::Choice {
            id: id.into(),
            label: crate::i18n::translate(label).into_owned(),
            options: options.iter().map(|option| crate::i18n::translate(option).into_owned()).collect(),
            default_index,
        };
        let mut def = DialogDef::new(crate::t!("Plot Stamp")).with_control(check("on", "Print the stamp on every plot", on));
        for pair in FIELDS.chunks(2) {
            let controls = pair
                .iter()
                .map(|(id, label)| check(id, label, field(&mut setup, id).is_some_and(|on| *on)))
                .collect();
            def = def.with_row(DialogRow::new(controls));
        }
        // The plain sans-serif stands first and is the stored empty name.
        let mut fonts = vec![crate::t!("Default").into_owned()];
        fonts.extend(crate::scene::text::sysfont::picker_families().iter().map(ToString::to_string));
        let font = fonts.iter().skip(1).position(|font| *font == setup.font).map_or(0, |at| at + 1);
        let mut def = def
            .with_control(DialogControl::Text {
                id: "text".into(),
                label: crate::t!("Own text").into_owned(),
                default: setup.text.clone(),
            })
            .with_row(DialogRow::new(vec![
                choice("corner", "Corner", &CORNERS.map(|(label, _)| label), usize::from(setup.corner.min(3))),
                choice("direction", "Direction", &["Horizontal", "Vertical"], usize::from(setup.vertical)),
            ]))
            .with_row(DialogRow::new(vec![
                number("x", "X offset (mm)", setup.offset[0], 0.0),
                number("y", "Y offset (mm)", setup.offset[1], 0.0),
            ]))
            .with_row(DialogRow::new(vec![
                DialogControl::Choice {
                    id: "font".into(),
                    label: crate::t!("Font").into_owned(),
                    options: fonts,
                    default_index: font,
                },
                number("height", "Height (mm)", setup.height, 0.5),
            ]));
        def.searchable = vec!["font".into()];
        def.width = Some(520.0);
        self.open_tool_form(def, ToolForm { event: |_, _| Task::none(), accept: accept_plot_stamp });
    }

    fn set_plot_stamp(&mut self, on: bool, setup: StampSetup) {
        self.plot_ui.plot_dialog.stamp = on;
        self.plot_ui.plot_dialog.stamp_setup = setup;
        self.save_config();
    }
}

fn accept_plot_stamp(app: &mut OpenCADStudio, values: FormValues) -> Task<Message> {
    let mut setup = app.plot_ui.plot_dialog.stamp_setup.clone();
    for (id, _) in FIELDS {
        if let Some(on) = field(&mut setup, id) {
            *on = values.on(id);
        }
    }
    setup.text = values.text("text").trim().to_string();
    setup.corner = values.index("corner") as u8;
    setup.vertical = values.index("direction") == 1;
    setup.offset = [values.number("x").max(0.0), values.number("y").max(0.0)];
    setup.font = if values.index("font") == 0 { String::new() } else { values.text("font") };
    setup.height = values.number("height").max(0.5);
    app.set_plot_stamp(values.on("on"), setup);
    Task::none()
}

fn stamp_flow(on: bool, setup: StampSetup) -> PromptFlow {
    Box::new(move |answers| {
        let q = &mut PromptAnswers::new(answers);
        let mut new = setup.clone();
        let mut shown = on;
        let step = (|| {
            let state = if on { "ON" } else { "OFF" };
            let option = q.keyword(
                crate::tf!("-PLOTSTAMP  Stamp is {state}. Enter an option [ON/OFF/Fields/User text/LOcation/Text properties] <exit>:")
                    .into_owned(),
                None,
                &[
                    ("ON", "ON"),
                    ("OFF", "OFF"),
                    ("Fields", "FIELDS"),
                    ("User text", "USER"),
                    ("LOcation", "LOCATION"),
                    ("Text properties", "TEXT"),
                ],
            )?;
            match option {
                "ON" | "OFF" => shown = option == "ON",
                "FIELDS" => {
                    for (id, label) in FIELDS {
                        let Some(value) = field(&mut new, id) else { continue };
                        let now = if *value { "Yes" } else { "No" };
                        let label = crate::i18n::translate(label);
                        *value = q.yes_no(crate::tf!("-PLOTSTAMP  {label}? [Yes/No] <{now}>:").into_owned(), *value)?;
                    }
                }
                "USER" => {
                    new.text = q.text(
                        crate::t!("-PLOTSTAMP  Enter your own text, or . for none:").into_owned(),
                        Some(new.text.clone()),
                    )?;
                    if new.text == "." {
                        new.text.clear();
                    }
                }
                "LOCATION" => {
                    let (_, now) = CORNERS[usize::from(new.corner.min(3))];
                    let corner = q.keyword(
                        crate::tf!("-PLOTSTAMP  Enter corner [BL/BR/TR/TL] <{now}>:").into_owned(),
                        Some(now),
                        &[("BL", "BL"), ("BR", "BR"), ("TR", "TR"), ("TL", "TL")],
                    )?;
                    new.corner = CORNERS.iter().position(|(_, id)| *id == corner).unwrap_or(0) as u8;
                    let now = if new.vertical { "Vertical" } else { "Horizontal" };
                    let turn = q.keyword(
                        crate::tf!("-PLOTSTAMP  Enter direction [Horizontal/Vertical] <{now}>:").into_owned(),
                        Some(now),
                        &[("Horizontal", "HORIZONTAL"), ("Vertical", "VERTICAL")],
                    )?;
                    new.vertical = turn == "VERTICAL";
                    for axis in 0..2 {
                        let now = new.offset[axis];
                        let name = ["X", "Y"][axis];
                        let value = q.number(crate::tf!("-PLOTSTAMP  Enter {name} offset in mm <{now}>:").into_owned(), now)?;
                        new.offset[axis] = value.max(0.0);
                    }
                }
                _ => {
                    let now = if new.font.is_empty() { "." } else { new.font.as_str() }.to_string();
                    let font = q.text(
                        crate::tf!("-PLOTSTAMP  Enter font name, or . for the default <{now}>:").into_owned(),
                        Some(now),
                    )?;
                    new.font = if font == "." { String::new() } else { font };
                    let now = new.height;
                    let height = q.number(crate::tf!("-PLOTSTAMP  Enter text height in mm <{now}>:").into_owned(), now)?;
                    if height <= 0.0 {
                        return Err(PromptStep::Retry("Invalid input."));
                    }
                    new.height = height;
                }
            }
            Ok(PromptStep::Run(format!("-PLOTSTAMP {}", serde_json::json!([shown, new]))))
        })();
        step.unwrap_or_else(|step| step)
    })
}

fn start_dash_plot_stamp(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    if let Some((_, rest)) = command_text.split_once(' ') {
        match serde_json::from_str::<(bool, StampSetup)>(rest) {
            Ok((on, setup)) => app.set_plot_stamp(on, setup),
            Err(_) => {
                app.command_line.push_error(crate::t!("Invalid input.").as_ref());
                return Some(app.finish_dispatch(command_text));
            }
        }
    }
    // It keeps asking for options until an empty Enter.
    let d = &app.plot_ui.plot_dialog;
    let command = ScriptPromptCommand::new("-PLOTSTAMP", stamp_flow(d.stamp, d.stamp_setup.clone())).raw_from(1);
    app.command_line.push_info(&command.prompt());
    app.command_line.set_step_options(command.options());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(app.finish_dispatch(command_text))
}

fn start_plot_stamp(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    if app.file_prompts_on_command_line() || app.lifecycle.headless {
        return start_dash_plot_stamp(app, "-PLOTSTAMP", i);
    }
    app.open_plot_stamp_window();
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(&["PLOTSTAMP", "DDPLOTSTAMP"], start_plot_stamp));
inventory::submit!(crate::app::commands::AppCommandStart::new(&["-PLOTSTAMP"], start_dash_plot_stamp));
inventory::submit!(crate::app::commands::AppCommandPrefix { prefix: "-PLOTSTAMP ", start: start_dash_plot_stamp });
inventory::submit!(crate::command::CommandRegistration { names: &["PLOTSTAMP", "-PLOTSTAMP"] });

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dash_plotstamp_sets_what_the_page_is_stamped_with() {
        let mut app = OpenCADStudio::new_for_test();
        app.lifecycle.headless = true;
        app.automation_op(r#"{"op":"new"}"#);
        let script = "-PLOTSTAMP\nON\nFields\nN\nY\nY\nN\nN\nN\nN\nN\nUser\nFor review\nLO\nTR\nV\n6\n8\nText\n.\n3\n\nLINE 0,0 9,9\n\n";
        assert_eq!(app.run_batch(script, &[]), 0);
        let setup = app.plot_ui.plot_dialog.stamp_setup.clone();
        assert!(app.plot_ui.plot_dialog.stamp && setup.drawing && setup.sheet && !setup.login && !setup.date);
        assert_eq!((setup.corner, setup.vertical, setup.offset, setup.height), (2, true, [6.0, 8.0], 3.0));
        let _ = app.dispatch_command("LAYOUT S Layout1");
        let page = app.layout_plot_page();
        let stamp = page.plot_stamp().expect("the page is stamped");
        assert!(stamp.label.ends_with(" | Layout1 | For review"), "{}", stamp.label);
        assert!(stamp.vertical && (page.paper_w - stamp.at[0] - 6.0).abs() < 1e-6, "{stamp:?}");
        // The three formats write it.
        let svg = crate::output::svg_export::build_svg(&page, None).unwrap();
        assert!(svg.contains("For review") && svg.contains("rotate(-90"), "{svg}");
        assert_eq!(app.run_batch("-PLOTSTAMP\nOFF\n\n", &[]), 0);
        assert!(app.layout_plot_page().plot_stamp().is_none());
    }

    #[test]
    fn the_window_keeps_what_was_chosen() {
        use crate::ui::window::plugin_dialog::PluginDialogMsg as D;
        let mut app = OpenCADStudio::new_for_test();
        app.open_plot_stamp_window();
        let values = [("text", "Copy 2")].map(|(id, text)| {
            (id.to_string(), ocs_plugin_api::dialog::DialogValue::Text(text.to_string()))
        });
        app.set_form_values(values);
        app.set_form_values([("on".to_string(), ocs_plugin_api::dialog::DialogValue::Bool(true))]);
        let _ = app.update(Message::PluginDialog(D::Submit));
        assert!(app.tool_form().is_none());
        assert!(app.plot_ui.plot_dialog.stamp);
        let kept = StampSetup { text: "Copy 2".into(), ..StampSetup::default() };
        assert_eq!(app.plot_ui.plot_dialog.stamp_setup, kept);
    }
}
