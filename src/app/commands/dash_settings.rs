//! `-COLOR` and `-UNITS`: the command-line forms scripts are written against,
//! asked in the reference order (#6444).

use super::*;
use super::styleprops::command_color;
use crate::command::{PromptAnswers, PromptFlow, PromptStep, ScriptPromptCommand};
use crate::ui::color_select::book::ColorBook;

fn start(app: &mut OpenCADStudio, i: usize, command: ScriptPromptCommand) {
    app.command_line.push_info(&command.prompt());
    app.command_line.set_step_options(command.options());
    app.tabs[i].active_cmd = Some(Box::new(command));
}

fn color_flow(current: String, books: Vec<ColorBook>) -> PromptFlow {
    Box::new(move |answers| {
        let q = &mut PromptAnswers::new(answers);
        let step = (|| {
            let color = q.answer(
                crate::tf!("-COLOR  Enter default object color [Truecolor/COlorbook] <{current}>:").into_owned(),
                Some(current.clone()),
                &[("Truecolor", "T"), ("COlorbook", "CO")],
            )?;
            if crate::command::keyword_matches("COlorbook", "CO", &color) {
                let names = books.iter().map(|book| book.name.as_str()).collect::<Vec<_>>().join(", ");
                let name = q.text(crate::tf!("-COLOR  Enter color book name ({names}):").into_owned(), None)?;
                let book = books.iter().find(|book| book.name.eq_ignore_ascii_case(name.trim()));
                let book = book.ok_or(PromptStep::Retry("No color book of that name."))?;
                let name = q.text(crate::t!("-COLOR  Enter color name:").into_owned(), None)?;
                let color = book.colors.iter().find(|color| color.name.eq_ignore_ascii_case(name.trim()));
                let (r, g, b) = color.ok_or(PromptStep::Retry("No color of that name in the book."))?.rgb;
                return Ok(PromptStep::Run(format!("COLOR {r},{g},{b}")));
            }
            if !crate::command::keyword_matches("Truecolor", "T", &color) {
                return match command_color(&color) {
                    Some(_) => Ok(PromptStep::Run(format!("COLOR {color}"))),
                    None => Err(PromptStep::Retry("Invalid color.")),
                };
            }
            let rgb = q.text(crate::t!("-COLOR  Red,Green,Blue:").into_owned(), None)?;
            match command_color(&rgb) {
                Some(document::types::Color::Rgb { .. }) => Ok(PromptStep::Run(format!(
                    "COLOR {}",
                    rgb.replace(' ', "")
                ))),
                _ => Err(PromptStep::Retry("Enter three whole numbers from 0 to 255, as 255,128,0.")),
            }
        })();
        step.unwrap_or_else(|step| step)
    })
}

fn start_dash_color(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use document::types::Color;
    let current = match app.tabs[i].scene.session.document.header.current_entity_color {
        Color::ByLayer => "BYLAYER".to_string(),
        Color::ByBlock => "BYBLOCK".to_string(),
        Color::Index(index) => index.to_string(),
        Color::Rgb { r, g, b } => format!("{r},{g},{b}"),
        Color::None => "BYLAYER".to_string(),
    };
    // The three numbers of a true colour are one answer, not a point.
    let command = ScriptPromptCommand::new("-COLOR", color_flow(current, crate::ui::color_select::book::read_all())).raw_from(1);
    start(app, i, command);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(&["-COLOR", "-COLOUR"], start_dash_color));

/// The drawing's units as `-UNITS` asks for them, angles in degrees.
#[derive(Clone)]
struct Units {
    linear: (i16, i16),
    angular: (i16, i16),
    base: f64,
    clockwise: bool,
}

/// A numbered list, one row for each format: `1. Scientific  1.55E+01`.
fn numbered<'a>(formats: impl Iterator<Item = (i16, &'static str, &'a str)>, first: i16) -> String {
    formats
        .map(|(code, label, sample)| format!("  {}. {}  {sample}\n", code + first, crate::i18n::translate(label)))
        .collect()
}

fn units_flow(now: Units) -> PromptFlow {
    use crate::modules::draw::units;
    Box::new(move |answers| {
        let q = &mut PromptAnswers::new(answers);
        // A whole number from `low` to `high`; Enter keeps `current`.
        let whole = |q: &mut PromptAnswers, prompt: String, current: i16, low: i16, high: i16| {
            let answer = q.text(prompt, Some(current.to_string()))?;
            let number = answer.trim().parse::<i16>().ok();
            number.filter(|n| (low..=high).contains(n)).ok_or(PromptStep::Retry("Invalid input."))
        };
        let step = (|| {
            let list = numbered(units::linear_formats(), 0);
            let current = now.linear.0.clamp(1, 5);
            let format = whole(
                q,
                format!("{list}{}", crate::tf!("-UNITS  Enter choice, 1 to 5 <{current}>:")),
                current,
                1,
                5,
            )?;
            // Fractions are asked for by their denominator.
            let precision = if format >= 4 {
                let current = 1_i16 << now.linear.1.clamp(0, 8);
                let answer = whole(
                    q,
                    crate::tf!("-UNITS  Enter denominator of smallest fraction to display (1, 2, 4, 8, 16, 32, 64, 128 or 256) <{current}>:").into_owned(),
                    current,
                    1,
                    256,
                )?;
                if answer.count_ones() != 1 {
                    return Err(PromptStep::Retry("Invalid input."));
                }
                answer.trailing_zeros() as i16
            } else {
                let current = now.linear.1;
                whole(
                    q,
                    crate::tf!("-UNITS  Enter number of digits to right of decimal point (0 to 8) <{current}>:").into_owned(),
                    current,
                    0,
                    8,
                )?
            };
            let list = numbered(units::angular_formats(), 1);
            let current = now.angular.0.clamp(0, 4) + 1;
            let angle = whole(
                q,
                format!("{list}{}", crate::tf!("-UNITS  Enter choice, 1 to 5 <{current}>:")),
                current,
                1,
                5,
            )?;
            let current = now.angular.1;
            let angle_precision = whole(
                q,
                crate::tf!("-UNITS  Enter number of fractional places for display of angles (0 to 8) <{current}>:").into_owned(),
                current,
                0,
                8,
            )?;
            let base = q.number(
                crate::tf!("-UNITS  Enter direction for angle 0 in degrees, 0 = East, 90 = North <{}>:", now.base).into_owned(),
                now.base,
            )?;
            let clockwise = q.yes_no(
                crate::tf!("-UNITS  Measure angles clockwise? [Yes/No] <{}>:", if now.clockwise { "Yes" } else { "No" }).into_owned(),
                now.clockwise,
            )?;
            Ok(PromptStep::Run(format!(
                "-UNITS {}",
                serde_json::json!([format, precision, angle - 1, angle_precision, base, clockwise])
            )))
        })();
        step.unwrap_or_else(|step| step)
    })
}

fn start_dash_units(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let header = &app.tabs[i].scene.session.document.header;
    let degrees = header.angle_base.to_degrees();
    let now = Units {
        linear: (header.linear_unit_format, header.linear_unit_precision),
        angular: (header.angular_unit_format, header.angular_unit_precision),
        base: (degrees * 1e6).round() / 1e6,
        clockwise: header.angle_direction != 0,
    };
    let insertion_units = header.insertion_units;
    let answers = command_text.split_once(' ').map(|(_, rest)| rest);
    let Some(answers) = answers else {
        start(app, i, ScriptPromptCommand::new("-UNITS", units_flow(now)));
        return Some(app.finish_dispatch(command_text));
    };
    type Answers = (i16, i16, i16, i16, f64, bool);
    let Ok(answers) = serde_json::from_str::<Answers>(answers) else {
        app.command_line.push_error(crate::t!("Invalid input.").as_ref());
        return Some(app.finish_dispatch(command_text));
    };
    let (linear_format, linear_precision, angular_format, angular_precision, base, clockwise) = answers;
    // The window's own OK does the rest.
    app.dialogs.drawing_units = Some(crate::ui::window::drawing_units::State {
        linear_format,
        linear_precision,
        angular_format,
        angular_precision,
        clockwise,
        base_angle: base.to_string(),
        insertion_units,
    });
    let task = app.update(Message::DrawingUnits(
        crate::ui::window::drawing_units::DrawingUnitsMsg::Apply,
    ));
    Some(Task::batch([task, app.finish_dispatch(command_text)]))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(&["-UNITS"], start_dash_units));
inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "-UNITS ",
    start: start_dash_units,
});
inventory::submit!(crate::command::CommandRegistration {
    names: &["-COLOR", "-UNITS", "-HATCHEDIT"]
});

#[cfg(test)]
mod tests {
    use crate::app::OpenCADStudio;
    use document::types::Color;

    fn run(lines: &str) -> OpenCADStudio {
        let mut app = OpenCADStudio::new_for_test();
        app.lifecycle.headless = true;
        app.automation_op(r#"{"op":"new"}"#);
        assert_eq!(app.run_batch(lines, &[]), 0, "{lines}");
        app
    }

    #[test]
    fn dash_color_takes_a_number_a_true_color_and_a_book_color() {
        let color = |lines: &str| {
            let app = run(lines);
            app.tabs[app.active_tab].scene.session.document.header.current_entity_color
        };
        assert_eq!(color("-COLOR 3\n"), Color::Index(3));
        assert_eq!(color("-COLOR\nT\n255,128,0\n"), Color::Rgb { r: 255, g: 128, b: 0 });
        assert_eq!(color("-COLOR\nred\n-COLOR\n\n"), Color::Index(1));
        let book = crate::ui::color_select::book::builtin().next().expect("a book ships");
        let first = &book.colors[0];
        let (r, g, b) = first.rgb;
        let lines = format!("-COLOR\nCO\n{}\n{}\n", book.name, first.name);
        assert_eq!(color(&lines), Color::Rgb { r, g, b });
    }

    #[test]
    fn dash_units_asks_in_the_reference_order() {
        let app = run("-UNITS\n4\n32\n2\n4\n90\nY\n");
        let header = &app.tabs[app.active_tab].scene.session.document.header;
        assert_eq!((header.linear_unit_format, header.linear_unit_precision), (4, 5));
        assert_eq!((header.angular_unit_format, header.angular_unit_precision), (1, 4));
        assert!((header.angle_base.to_degrees() - 90.0).abs() < 1e-9);
        assert_eq!(header.angle_direction, 1);
        // Enter keeps each value.
        let kept = run("-UNITS\n4\n32\n2\n4\n90\nY\n-UNITS\n\n\n\n\n\n\n");
        let again = &kept.tabs[kept.active_tab].scene.session.document.header;
        assert_eq!((again.linear_unit_format, again.linear_unit_precision), (4, 5));
        assert_eq!(again.angle_direction, 1);
    }

    #[test]
    fn a_layout_is_saved_as_a_template_of_its_own() {
        let dir = std::env::temp_dir().join(format!("ocs-layout-saveas-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("One sheet.dwt");
        let _ = std::fs::remove_file(&file);
        let mut app = run("LINE 0,0 10,0\n-LAYER N WALLS\n-LAYOUT N Second\n");
        let _ = app.dispatch_command("LAYOUT S Second");
        let save = format!("CIRCLE 5,5 2\n-LAYOUT SA Second \"{}\"\n", file.display());
        assert_eq!(app.run_batch(&save, &[]), 0);
        assert!(app.tabs[app.active_tab].scene.layout_names().len() > 2, "the drawing keeps its sheets");
        let doc = crate::io::load_file(&file).unwrap();
        assert_eq!(crate::scene::layout::sheet_layouts(&doc, "*"), ["Second"]);
        assert!(doc.layers.get("WALLS").is_some());
        let kinds: Vec<_> = doc.entities().filter(|e| !matches!(e, document::EntityType::Viewport(_))).collect();
        assert!(matches!(kinds[..], [document::EntityType::Circle(_)]), "{}", kinds.len());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
