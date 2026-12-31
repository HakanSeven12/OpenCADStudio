//! Command-line forms of the table commands (-LAYER, -PURGE, -STYLE,
//! -DIMSTYLE, -LAYOUT, -PLOT) in the prompt order scripts are written
//! against. Each one is a [`ScriptPromptCommand`] whose answers come back
//! here as `-NAME [answers…]` (a JSON array) and run on the same document
//! operations the dialogs and the inline `NAME <sub>` handlers use.

use super::*;
use crate::command::{PromptAnswers, PromptFlow, PromptStep, ScriptPromptCommand};
use crate::entities::prompt_values;

/// A translated line without Fluent's isolation marks around its values.
macro_rules! trp {
    ($($arg:tt)*) => {
        crate::i18n::plain(crate::tr!($($arg)*))
    };
}
use crate::io::xref_model::wildcard_match;
use crate::ui::messages::LayoutMsg;

/// Run a flow written as straight-line prompts (`?` returns the step).
fn flow(
    f: impl Fn(&mut PromptAnswers) -> Result<PromptStep, PromptStep> + Send + 'static,
) -> PromptFlow {
    Box::new(move |answers| f(&mut PromptAnswers::new(answers)).unwrap_or_else(|step| step))
}

/// The finished answers as the `-NAME [...]` line the dispatcher runs.
fn run(name: &str, args: &[&str]) -> Result<PromptStep, PromptStep> {
    Ok(PromptStep::Run(format!(
        "{name} {}",
        serde_json::json!(args)
    )))
}

/// A typed factor, such as a percentage or a width factor: arithmetic works
/// (`=100/4`), a unit name does not.
fn factor(text: &str) -> Option<f64> {
    crate::entities::entry::parse_entry(text, crate::entities::entry::EntryKind::Scalar).ok()
}

/// A `.lin`-style list of lengths, such as `1.5,-0.25,0,-0.75`.
fn parse_linetype_pattern(text: &str) -> Option<Vec<f64>> {
    text.split(',')
        .map(crate::entities::common::parse_length)
        .collect()
}

/// `name` matches one of the comma-separated, wildcard-capable `list`.
fn listed(name: &str, list: &str) -> bool {
    list.split(',')
        .map(str::trim)
        .filter(|pattern| !pattern.is_empty())
        .any(|pattern| wildcard_match(name, pattern))
}

/// Split a command line into words, keeping a `"double quoted"` run (which may
/// be empty or hold spaces) as one word without its quotes.
pub(super) fn split_quoted(line: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut quoted = false;
    for c in line.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                word.get_or_insert_with(String::new);
            }
            c if c.is_whitespace() && !quoted => words.extend(word.take()),
            c => word.get_or_insert_with(String::new).push(c),
        }
    }
    words.extend(word);
    words
}

const LINETYPE_OPTIONS: [(&str, &str); 9] = [
    ("?", "?"),
    ("Create", "CREATE"),
    ("Delete", "DELETE"),
    ("Export", "EXPORT"),
    ("Load", "LOAD"),
    ("RELoad", "RELOAD"),
    ("Rename", "RENAME"),
    ("SAve", "SAVE"),
    ("Set", "SET"),
];

fn linetype_flow() -> PromptFlow {
    flow(|q| {
        let option = q.keyword(
            crate::t!(
                "-LINETYPE  Enter an option [?/Create/Delete/Export/Load/RELoad/Rename/SAve/Set]:"
            )
            .into_owned(),
            None,
            &LINETYPE_OPTIONS,
        )?;
        if matches!(option, "?" | "RELOAD") {
            return run("-LINETYPE", &[option]);
        }
        // Typed answers, as a script or a LISP `command` call gives them:
        // the names, then the file; Enter keeps the program's library.
        if option == "LOAD" {
            let names = q.text(
                crate::t!("-LINETYPE  Enter linetype(s) to load:").into_owned(),
                None,
            )?;
            let file = q.text(
                crate::t!("-LINETYPE  Enter name of linetype file <program library>:")
                    .into_owned(),
                Some(String::new()),
            )?;
            return run("-LINETYPE", &[option, &names, &file]);
        }
        if option == "EXPORT" {
            let names = q.text(
                crate::t!("-LINETYPE  Enter linetype names to export <*>:").into_owned(),
                Some("*".into()),
            )?;
            let file = q.text(
                crate::t!("-LINETYPE  Enter file to write:").into_owned(),
                None,
            )?;
            return run("-LINETYPE", &[option, &names, &file]);
        }
        let name = q.text(
            crate::t!("-LINETYPE  Enter linetype name:").into_owned(),
            None,
        )?;
        match option {
            "CREATE" => {
                let description = q.text(
                    crate::t!("-LINETYPE  Enter description <none>:").into_owned(),
                    Some(String::new()),
                )?;
                let pattern = q.text(
                    crate::t!("-LINETYPE  Enter pattern, for example 1.5,-0.25,0,-0.75:")
                        .into_owned(),
                    None,
                )?;
                run("-LINETYPE", &[option, &name, &description, &pattern])
            }
            "RENAME" => {
                let new = q.text(
                    crate::t!("-LINETYPE  Enter new linetype name:").into_owned(),
                    None,
                )?;
                run("-LINETYPE", &[option, &name, &new])
            }
            _ => run("-LINETYPE", &[option, &name]),
        }
    })
}

const LAYER_OPTIONS: [(&str, &str); 19] = [
    ("?", "?"),
    ("Make", "MAKE"),
    ("Set", "SET"),
    ("New", "NEW"),
    ("Rename", "RENAME"),
    ("ON", "ON"),
    ("OFF", "OFF"),
    ("Color", "COLOR"),
    ("Ltype", "LTYPE"),
    ("LWeight", "LWEIGHT"),
    ("TRansparency", "TRANSPARENCY"),
    ("Description", "DESCRIPTION"),
    ("MATerial", "MATERIAL"),
    ("Plot", "PLOT"),
    ("Pstyle", "PSTYLE"),
    ("Freeze", "FREEZE"),
    ("Thaw", "THAW"),
    ("LOck", "LOCK"),
    ("Unlock", "UNLOCK"),
];

fn layer_flow(current: String) -> PromptFlow {
    flow(move |q| {
        let option = q.keyword(
            crate::t!(
                "-LAYER  Enter an option [?/Make/Set/New/Rename/ON/OFF/Color/Ltype/LWeight/TRansparency/Description/MATerial/Plot/Pstyle/Freeze/Thaw/LOck/Unlock]:"
            )
            .into_owned(),
            None,
            &LAYER_OPTIONS,
        )?;
        let current_list = |q: &mut PromptAnswers| {
            q.text(
                crate::t!(
                    "-LAYER  Enter name list of layer(s) <%{name}>:",
                    name = current
                )
                .into_owned(),
                Some(current.clone()),
            )
        };
        match option {
            "?" => {
                let names = q.text(
                    crate::t!("-LAYER  Enter layer name(s) to list <*>:").into_owned(),
                    Some("*".into()),
                )?;
                run("-LAYER", &[option, &names])
            }
            "MAKE" | "SET" => {
                let prompt = if option == "MAKE" {
                    "-LAYER  Enter name for new layer (becomes the current layer) <%{name}>:"
                } else {
                    "-LAYER  Enter layer name to make current <%{name}>:"
                };
                let name = q.text(
                    crate::t!(prompt, name = current).into_owned(),
                    Some(current.clone()),
                )?;
                run("-LAYER", &[option, &name])
            }
            "NEW" => {
                let names = q.text(
                    crate::t!("-LAYER  Enter name list for new layer(s):").into_owned(),
                    None,
                )?;
                run("-LAYER", &[option, &names])
            }
            "RENAME" => {
                let old = q.text(
                    crate::t!("-LAYER  Enter old layer name:").into_owned(),
                    None,
                )?;
                let new = q.text(
                    crate::t!("-LAYER  Enter new layer name:").into_owned(),
                    None,
                )?;
                run("-LAYER", &[option, &old, &new])
            }
            "COLOR" => {
                let color = q.text(
                    crate::t!("-LAYER  Enter color name or number (1-255):").into_owned(),
                    None,
                )?;
                if !matches!(
                    crate::ui::window::attman_dialog::parse_color(&color),
                    Some(document::types::Color::Index(_))
                ) {
                    return Err(PromptStep::Retry("Invalid input."));
                }
                let names = current_list(q)?;
                run("-LAYER", &[option, &color, &names])
            }
            "LTYPE" => {
                let linetype = q.text(
                    crate::t!("-LAYER  Enter a loaded linetype name <Continuous>:").into_owned(),
                    Some("Continuous".into()),
                )?;
                let names = current_list(q)?;
                run("-LAYER", &[option, &linetype, &names])
            }
            "LWEIGHT" => {
                let weight = q.text(
                    crate::t!("-LAYER  Enter lineweight (0.0mm - 2.11mm):").into_owned(),
                    None,
                )?;
                if crate::ui::window::attman_dialog::parse_lineweight(&weight).is_none() {
                    return Err(PromptStep::Retry("Invalid input."));
                }
                let names = current_list(q)?;
                run("-LAYER", &[option, &weight, &names])
            }
            "TRANSPARENCY" => {
                let value = q.text(
                    crate::t!("-LAYER  Enter transparency value (0-100):").into_owned(),
                    None,
                )?;
                // A percentage is a factor (`=100/4`): handed on as the number.
                let Some(percent) = factor(&value).filter(|p| (0.0..=100.0).contains(p)) else {
                    return Err(PromptStep::Retry("Invalid input."));
                };
                let names = current_list(q)?;
                run("-LAYER", &[option, &percent.to_string(), &names])
            }
            "DESCRIPTION" => {
                let description = q.text(
                    crate::t!("-LAYER  Enter a description for the layer(s):").into_owned(),
                    None,
                )?;
                let names = current_list(q)?;
                run("-LAYER", &[option, &description, &names])
            }
            "MATERIAL" => {
                let material = q.text(
                    crate::t!("-LAYER  Enter a material name <ByLayer>:").into_owned(),
                    Some("ByLayer".into()),
                )?;
                let names = current_list(q)?;
                run("-LAYER", &[option, &material, &names])
            }
            "PSTYLE" => {
                let style = q.text(
                    crate::t!("-LAYER  Enter a plot style name <Normal>:").into_owned(),
                    Some("Normal".into()),
                )?;
                let names = current_list(q)?;
                run("-LAYER", &[option, &style, &names])
            }
            "PLOT" => {
                let plot = q.keyword(
                    crate::t!("-LAYER  Enter a plotting preference [Plot/No plot] <Plot>:")
                        .into_owned(),
                    Some("PLOT"),
                    &[("Plot", "PLOT"), ("No plot", "NOPLOT")],
                )?;
                let names = current_list(q)?;
                run("-LAYER", &[option, plot, &names])
            }
            // ON / OFF / Freeze / Thaw / LOck / Unlock
            _ => {
                let names = q.text(
                    crate::t!("-LAYER  Enter name list of layer(s):").into_owned(),
                    None,
                )?;
                run("-LAYER", &[option, &names])
            }
        }
    })
}

const PURGE_TYPES: [(&str, &str); 19] = [
    ("Blocks", "BLOCKS"),
    ("DEtailviewstyles", "DETAILVIEWSTYLES"),
    ("Dimstyles", "DIMSTYLES"),
    ("Groups", "GROUPS"),
    ("LAyers", "LAYERS"),
    ("LTypes", "LINETYPES"),
    ("MAterials", "MATERIALS"),
    ("MLeaderstyles", "MLEADERSTYLES"),
    ("Mlinestyles", "MLINESTYLES"),
    ("Plotstyles", "PLOTSTYLES"),
    ("SHapes", "SHAPES"),
    ("textSTyles", "STYLES"),
    ("Tablestyles", "TABLESTYLES"),
    ("Visualstyles", "VISUALSTYLES"),
    ("Regapps", "REGAPPS"),
    ("Zero-length geometry", "ZEROLENGTH"),
    ("Empty text objects", "EMPTYTEXT"),
    ("Orphaned data", "ORPHANED"),
    ("All", "ALL"),
];

fn purge_flow() -> PromptFlow {
    flow(|q| {
        let kind = q.keyword(
            crate::t!(
                "-PURGE  Enter type of unused objects to purge [Blocks/DEtailviewstyles/Dimstyles/Groups/LAyers/LTypes/MAterials/MLeaderstyles/Mlinestyles/Plotstyles/SHapes/textSTyles/Tablestyles/Visualstyles/Regapps/Zero-length geometry/Empty text objects/Orphaned data/All]:"
            )
            .into_owned(),
            None,
            &PURGE_TYPES,
        )?;
        if matches!(kind, "ZEROLENGTH" | "EMPTYTEXT" | "ORPHANED") {
            return run("-PURGE", &[kind, "*"]);
        }
        let names = q.text(
            crate::t!("-PURGE  Enter name(s) to purge <*>:").into_owned(),
            Some("*".into()),
        )?;
        q.yes_no(
            crate::t!("-PURGE  Verify each name to be purged? [Yes/No] <Y>:").into_owned(),
            true,
        )?;
        run("-PURGE", &[kind, &names])
    })
}

/// A text style's values as -STYLE offers them for defaults.
#[derive(Clone)]
struct StyleDefaults {
    name: String,
    /// The font as the font prompt offers it: the TrueType family, or the
    /// SHX file (with its big font after a comma).
    font: String,
    height: f64,
    width: f64,
    oblique: f64,
    annotative: bool,
    orientation: bool,
    /// The font is a TrueType family.
    true_type: bool,
}

/// What -STYLE knows before it asks: the styles and the fonts it can find.
#[derive(Clone)]
struct StyleFlowContext {
    current: String,
    styles: Vec<StyleDefaults>,
    /// The fonts a typed name is looked up in (lower case): stroke font
    /// stems and TrueType families.
    fonts: Vec<String>,
}

/// `name` names a font -STYLE can use: a known stroke font (with or without
/// `.shx`, a big font after a comma) or an installed TrueType family or file.
fn style_font_available(fonts: &[String], name: &str) -> bool {
    let font = name.split(',').next().unwrap_or("").trim().to_ascii_lowercase();
    let stem = font
        .strip_suffix(".shx")
        .or_else(|| font.strip_suffix(".ttf"))
        .unwrap_or(&font);
    !stem.is_empty() && fonts.iter().any(|known| known == stem || *known == font)
}

/// A Yes/No answer whose refusal is "Yes or No, please."
fn style_yes_no(q: &mut PromptAnswers, prompt: String, default: bool) -> Result<bool, PromptStep> {
    match q.yes_no(prompt, default) {
        Err(PromptStep::Retry(_)) => Err(PromptStep::Retry("Yes or No, please.")),
        other => other,
    }
}

fn style_flow(context: StyleFlowContext) -> PromptFlow {
    flow(move |q| {
        let current = &context.current;
        let name = q.text(
            trp!("text-style", "cmd-name", name = current.clone()),
            Some(current.clone()),
        )?;
        if name == "?" {
            let pattern = q.text(trp!("text-style", "cmd-list"), Some("*".into()))?;
            return run("-STYLE", &["?", &pattern]);
        }
        let existing = context
            .styles
            .iter()
            .find(|style| style.name.eq_ignore_ascii_case(&name))
            .cloned();
        let base = existing.clone().unwrap_or(StyleDefaults {
            name: String::new(),
            font: "txt".into(),
            height: 0.0,
            width: 1.0,
            oblique: 0.0,
            annotative: false,
            orientation: false,
            true_type: false,
        });
        // The name's answer: a new style, or an existing one with its
        // TrueType face named.
        let info = match &existing {
            None => trp!("text-style", "info-new"),
            Some(style) if style.true_type => format!(
                "{}{}",
                trp!("text-style", "info-existing"),
                trp!("text-style", "info-full-font", font = style.font.clone())
            ),
            Some(_) => trp!("text-style", "info-existing"),
        };
        let font = q.text(
            format!(
                "{info}
{}",
                trp!("text-style", "cmd-font", font = base.font.clone())
            ),
            Some(base.font.clone()),
        )?;
        if !style_font_available(&context.fonts, &font) {
            return run("-STYLE", &["FONT_MISSING"]);
        }
        // Annotative is an option of the height prompt, which is asked again
        // after it.
        let mut annotative = base.annotative;
        let mut orientation = base.orientation;
        let height = loop {
            let answer = q.text(
                trp!(
                    "text-style",
                    "cmd-height",
                    value = prompt_values::length(base.height)
                ),
                Some(base.height.to_string()),
            )?;
            let answer = answer.trim();
            if answer.eq_ignore_ascii_case("A") || answer.eq_ignore_ascii_case("ANNOTATIVE") {
                annotative = style_yes_no(q, trp!("text-style", "cmd-annotative"), true)?;
                orientation = annotative
                    && style_yes_no(q, trp!("text-style", "cmd-orientation"), false)?;
                continue;
            }
            match crate::entities::common::parse_typed_length(answer) {
                None => {
                    return Err(PromptStep::Retry(
                        "Requires numeric distance, two points, or option keyword.",
                    ))
                }
                Some(value) if value < 0.0 => {
                    return Err(PromptStep::Retry("Value must be positive."))
                }
                Some(value) => break value,
            }
        };
        let width = q.text(
            trp!(
                "text-style",
                "cmd-width",
                value = prompt_values::decimal(base.width)
            ),
            Some(base.width.to_string()),
        )?;
        let width = match factor(&width) {
            None => return Err(PromptStep::Retry("Requires numeric value.")),
            Some(value) if value <= 0.0 => {
                return Err(PromptStep::Retry("Value must be positive and nonzero."))
            }
            Some(value) if !(0.01..=100.0).contains(&value) => {
                return Err(PromptStep::Retry("Width factor out of range (0.01 to 100.0)."))
            }
            Some(value) => value,
        };
        let oblique = q.text(
            trp!(
                "text-style",
                "cmd-oblique",
                value = prompt_values::angle(base.oblique.to_radians())
            ),
            // In degrees whatever the drawing's angle unit, as Enter takes it.
            Some(format!("{}d", base.oblique)),
        )?;
        let oblique = crate::entities::common::parse_typed_angle(&oblique).map(f64::to_degrees);
        let oblique = match oblique {
            None => return Err(PromptStep::Retry("Requires valid numeric angle or two points.")),
            Some(value) if value.abs() > 85.0 => {
                return Err(PromptStep::Retry("Obliquing angle too large."))
            }
            Some(value) => value,
        };
        let backwards = style_yes_no(
            q,
            crate::t!("-STYLE  Display text backwards? [Yes/No] <No>:").into_owned(),
            false,
        )?;
        let upside_down = style_yes_no(
            q,
            crate::t!("-STYLE  Display text upside-down? [Yes/No] <No>:").into_owned(),
            false,
        )?;
        // Only shape fonts can stand vertically, so only they ask.
        let vertical = shape_font(&font)
            && style_yes_no(q, trp!("text-style", "cmd-vertical"), false)?;
        let flag = |on: bool| if on { "Y" } else { "N" };
        run(
            "-STYLE",
            &[
                existing.as_ref().map_or(name.trim(), |style| style.name.as_str()),
                &font,
                &height.to_string(),
                &width.to_string(),
                // Degrees, marked so the drawing's angle unit cannot change it.
                &format!("{oblique}d"),
                flag(backwards),
                flag(upside_down),
                flag(vertical),
                flag(annotative),
                flag(orientation),
            ],
        )
    })
}

fn shape_font(font: &str) -> bool {
    let font = font.split(',').next().unwrap_or("").trim();
    matches!(
        crate::ui::font_picker::FontChoice::of_name(font),
        crate::ui::font_picker::FontChoice::Stroke(_)
    ) || (!font.contains('.') && !crate::scene::text::sysfont::has_family(font))
}

fn dimstyle_flow(current: String, existing: Vec<String>) -> PromptFlow {
    flow(move |q| {
        let option = q.keyword(
            crate::t!(
                "-DIMSTYLE  Enter a dimension style option [ANnotative/Save/Restore/STatus/Variables/Compare/Rename/Delete/Apply/?] <Restore>:"
            )
            .into_owned(),
            Some("RESTORE"),
            &[
                ("ANnotative", "ANNOTATIVE"),
                ("Save", "SAVE"),
                ("Restore", "RESTORE"),
                ("STatus", "STATUS"),
                ("Variables", "VARIABLES"),
                ("Compare", "COMPARE"),
                ("Rename", "RENAME"),
                ("Delete", "DELETE"),
                ("Apply", "APPLY"),
                ("?", "?"),
            ],
        )?;
        match option {
            // A new style, annotative or not; -DIMSTYLE asks again after it.
            "ANNOTATIVE" => {
                let annotative = q.yes_no(
                    crate::t!("-DIMSTYLE  Create annotative dimension style [Yes/No] <Yes>:")
                        .into_owned(),
                    true,
                )?;
                let name = q.text(
                    crate::t!("-DIMSTYLE  Enter name for new dimension style or [?]:").into_owned(),
                    None,
                )?;
                if name == "?" {
                    return run("-DIMSTYLE", &["?", "*"]);
                }
                run(
                    "-DIMSTYLE",
                    &["ANNOTATIVE", &name, if annotative { "1" } else { "0" }],
                )
            }
            "APPLY" => run("-DIMSTYLE", &["APPLY"]),
            "SAVE" => {
                let name = q.text(
                    crate::t!("-DIMSTYLE  Enter name for new dimension style or [?]:").into_owned(),
                    None,
                )?;
                if name == "?" {
                    return run("-DIMSTYLE", &["?", "*"]);
                }
                if existing
                    .iter()
                    .any(|style| style.eq_ignore_ascii_case(&name))
                    && !q.yes_no(
                        crate::t!(
                            "-DIMSTYLE  That name is already in use, redefine it? [Yes/No] <No>:"
                        )
                        .into_owned(),
                        false,
                    )?
                {
                    return Ok(PromptStep::Finish);
                }
                run("-DIMSTYLE", &[option, &name])
            }
            "RESTORE" => {
                let name = q.text(
                    crate::t!(
                        "-DIMSTYLE  Enter a dimension style name, [?] or <select dimension>:"
                    )
                    .into_owned(),
                    Some(String::new()),
                )?;
                if name == "?" {
                    return run("-DIMSTYLE", &["?", "*"]);
                }
                if name.is_empty() {
                    return run("-DIMSTYLE", &["RESTORE_PICK"]);
                }
                run("-DIMSTYLE", &[option, &name])
            }
            "VARIABLES" => {
                let name = q.text(
                    crate::t!(
                        "-DIMSTYLE  Enter a dimension style name or [?] <%{name}>:",
                        name = current
                    )
                    .into_owned(),
                    Some(current.clone()),
                )?;
                if name == "?" {
                    return run("-DIMSTYLE", &["?", "*"]);
                }
                run("-DIMSTYLE", &[option, &name])
            }
            "RENAME" => {
                let old = q.text(
                    crate::t!("-DIMSTYLE  Enter the dimension style name to rename:")
                        .into_owned(),
                    None,
                )?;
                if old == "?" {
                    return run("-DIMSTYLE", &["?", "*"]);
                }
                let new_name = q.text(
                    crate::t!("-DIMSTYLE  Enter the new name for the style:")
                        .into_owned(),
                    None,
                )?;
                run("-DIMSTYLE", &[option, &old, &new_name])
            }
            "DELETE" => {
                let name = q.text(
                    crate::t!("-DIMSTYLE  Enter the dimension style name to delete:")
                        .into_owned(),
                    None,
                )?;
                if name == "?" {
                    return run("-DIMSTYLE", &["?", "*"]);
                }
                if !q.yes_no(
                    crate::tf!("-DIMSTYLE  Delete style '{}'? [Yes/No] <No>:", name)
                        .into_owned(),
                    false,
                )? {
                    return Ok(PromptStep::Finish);
                }
                run("-DIMSTYLE", &[option, &name])
            }
            "STATUS" => run("-DIMSTYLE", &["VARIABLES", &current]),
            "COMPARE" => {
                let name = q.text(
                    crate::t!(
                        "-DIMSTYLE  Compare styles, first name or [?]:"
                    )
                    .into_owned(),
                    None,
                )?;
                if name == "?" {
                    return run("-DIMSTYLE", &["?", "*"]);
                }
                let other = q.text(
                    crate::t!(
                        "-DIMSTYLE  Compare styles, the second name:"
                    )
                    .into_owned(),
                    None,
                )?;
                run("-DIMSTYLE", &[option, &name, &other])
            }
            _ => {
                let names = q.text(
                    crate::t!("-DIMSTYLE  Enter dimension style(s) to list <*>:").into_owned(),
                    Some("*".into()),
                )?;
                run("-DIMSTYLE", &["?", &names])
            }
        }
    })
}

fn layout_flow(current: String, next: String) -> PromptFlow {
    flow(move |q| {
        let option = q.keyword(
            crate::t!(
                "-LAYOUT  Enter layout option [Copy/Delete/New/Template/Rename/SAveas/Set/?] <Set>:"
            )
            .into_owned(),
            Some("SET"),
            &[
                ("Copy", "COPY"),
                ("Delete", "DELETE"),
                ("New", "NEW"),
                ("Template", "TEMPLATE"),
                ("Rename", "RENAME"),
                ("SAveas", "SAVEAS"),
                ("Set", "SET"),
                ("?", "?"),
            ],
        )?;
        let named = |q: &mut PromptAnswers, prompt: &str| {
            q.text(
                crate::t!(prompt, name = current).into_owned(),
                Some(current.clone()),
            )
        };
        match option {
            "COPY" => {
                let source = named(q, "-LAYOUT  Enter name of layout to copy <%{name}>:")?;
                let copy = format!("{source} (2)");
                let name = q.text(
                    crate::t!(
                        "-LAYOUT  Enter layout name for copy <%{name}>:",
                        name = copy
                    )
                    .into_owned(),
                    Some(copy.clone()),
                )?;
                run("-LAYOUT", &[option, &source, &name])
            }
            "DELETE" => {
                let name = named(q, "-LAYOUT  Enter name of layout to delete <%{name}>:")?;
                run("-LAYOUT", &[option, &name])
            }
            "NEW" => {
                let name = q.text(
                    crate::t!("-LAYOUT  Enter name of new layout <%{name}>:", name = next)
                        .into_owned(),
                    Some(next.clone()),
                )?;
                run("-LAYOUT", &[option, &name])
            }
            "TEMPLATE" => {
                // An empty name picks the drawing in a file dialog.
                let file = q.text(
                    crate::t!("-LAYOUT  Enter template file name <select a file>:").into_owned(),
                    Some(String::new()),
                )?;
                if file.trim().is_empty() {
                    return run("-LAYOUT", &[option]);
                }
                let layouts = q.text(
                    crate::t!("-LAYOUT  Enter layout(s) to insert <*>:").into_owned(),
                    Some("*".into()),
                )?;
                run("-LAYOUT", &[option, file.trim().trim_matches('"'), &layouts])
            }
            "RENAME" => {
                let old = named(q, "-LAYOUT  Enter layout to rename <%{name}>:")?;
                let new = q.text(
                    crate::t!("-LAYOUT  Enter new layout name:").into_owned(),
                    None,
                )?;
                run("-LAYOUT", &[option, &old, &new])
            }
            "SAVEAS" => {
                let name = named(q, "-LAYOUT  Enter layout to save to template <%{name}>:")?;
                // An empty name picks the file in a dialog.
                let file = q.text(
                    crate::t!("-LAYOUT  Enter template file to write <select a file>:").into_owned(),
                    Some(String::new()),
                )?;
                run("-LAYOUT", &[option, &name, file.trim().trim_matches('"')])
            }
            "SET" => {
                let name = named(q, "-LAYOUT  Enter layout to make current <%{name}>:")?;
                run("-LAYOUT", &[option, &name])
            }
            _ => run("-LAYOUT", &["?"]),
        }
    })
}

/// What -PLOT starts from: the active layout and the plot dialog's setup.
#[cfg(not(target_arch = "wasm32"))]
struct PlotDefaults {
    layout: String,
    stem: String,
    paper: String,
    orientation: String,
    style: String,
}

#[cfg(not(target_arch = "wasm32"))]
fn plot_flow(d: PlotDefaults) -> PromptFlow {
    flow(move |q| {
        let mut req = serde_json::Map::new();
        let detailed = q.yes_no(
            crate::t!("-PLOT  Detailed plot configuration? [Yes/No] <No>:").into_owned(),
            false,
        )?;
        let layout = q.text(
            crate::t!("-PLOT  Enter a layout name <%{name}>:", name = d.layout).into_owned(),
            Some(d.layout.clone()),
        )?;
        let model = layout.eq_ignore_ascii_case("Model");
        req.insert("layout".into(), layout.clone().into());
        if !detailed {
            q.text(
                crate::t!("-PLOT  Enter a page setup name <>:").into_owned(),
                Some(String::new()),
            )?;
        }
        let device = q.text(
            crate::t!(
                "-PLOT  Enter an output device name <%{name}>:",
                name = "PDF"
            )
            .into_owned(),
            Some("PDF".into()),
        )?;
        if detailed {
            let paper = q.text(
                crate::t!("-PLOT  Enter paper size <%{name}>:", name = d.paper).into_owned(),
                Some(d.paper.clone()),
            )?;
            req.insert("paper".into(), paper.into());
            q.keyword(
                crate::t!("-PLOT  Enter paper units [Inches/Millimeters] <Millimeters>:")
                    .into_owned(),
                Some("MILLIMETERS"),
                &[("Inches", "INCHES"), ("Millimeters", "MILLIMETERS")],
            )?;
            let landscape = d.orientation.eq_ignore_ascii_case("Landscape");
            let orientation = q.keyword(
                crate::t!(
                    "-PLOT  Enter drawing orientation [Portrait/Landscape] <%{name}>:",
                    name = d.orientation
                )
                .into_owned(),
                Some(if landscape { "LANDSCAPE" } else { "PORTRAIT" }),
                &[("Portrait", "PORTRAIT"), ("Landscape", "LANDSCAPE")],
            )?;
            req.insert("orientation".into(), orientation.into());
            let upside_down = q.yes_no(
                crate::t!("-PLOT  Plot upside down? [Yes/No] <No>:").into_owned(),
                false,
            )?;
            req.insert("upside_down".into(), upside_down.into());
            let (areas, default): (&[(&str, &str)], &str) = if model {
                (
                    &[
                        ("Display", "DISPLAY"),
                        ("Extents", "EXTENTS"),
                        ("Limits", "LIMITS"),
                        ("Window", "WINDOW"),
                    ],
                    "EXTENTS",
                )
            } else {
                (
                    &[
                        ("Display", "DISPLAY"),
                        ("Extents", "EXTENTS"),
                        ("Layout", "LAYOUT"),
                        ("Window", "WINDOW"),
                    ],
                    "LAYOUT",
                )
            };
            let area = q.keyword(
                crate::t!(
                    "-PLOT  Enter plot area [Display/Extents/Limits/Layout/Window] <%{name}>:",
                    name = default
                )
                .into_owned(),
                Some(default),
                areas,
            )?;
            req.insert("area".into(), area.to_ascii_lowercase().into());
            if area == "WINDOW" {
                let mut window = Vec::new();
                for prompt in [
                    "-PLOT  Enter lower left corner of window <0,0>:",
                    "-PLOT  Enter upper right corner of window <0,0>:",
                ] {
                    let corner = q.text(crate::t!(prompt).into_owned(), Some("0,0".into()))?;
                    let xy = parse_xy(&corner).ok_or(PromptStep::Retry("Invalid input."))?;
                    window.extend(xy);
                }
                req.insert("window".into(), serde_json::json!(window));
            }
            let fit_default = if model { "Fit" } else { "1:1" };
            let scale = q.text(
                crate::t!(
                    "-PLOT  Enter plot scale (Plotted Millimeters=Drawing Units) or [Fit] <%{name}>:",
                    name = fit_default
                )
                .into_owned(),
                Some(fit_default.into()),
            )?;
            if scale.to_ascii_uppercase().starts_with('F') {
                req.insert("fit".into(), true.into());
            } else {
                let scale = scale.replace('=', ":");
                let ratio = if scale.contains(':') {
                    scale
                } else {
                    format!("1:{scale}")
                };
                req.insert("scale".into(), ratio.into());
            }
            let offset = q.text(
                crate::t!("-PLOT  Enter plot offset (x,y) or [Center] <Center>:").into_owned(),
                Some("Center".into()),
            )?;
            if offset.to_ascii_uppercase().starts_with('C') {
                req.insert("center".into(), true.into());
            } else {
                let [x, y] = parse_xy(&offset).ok_or(PromptStep::Retry("Invalid input."))?;
                req.insert("center".into(), false.into());
                req.insert("offset_x".into(), x.into());
                req.insert("offset_y".into(), y.into());
            }
            if q.yes_no(
                crate::t!("-PLOT  Plot with plot styles? [Yes/No] <Yes>:").into_owned(),
                true,
            )? {
                let style = q.text(
                    crate::t!(
                        "-PLOT  Enter plot style table name (enter . for none) <%{name}>:",
                        name = d.style
                    )
                    .into_owned(),
                    Some(d.style.clone()),
                )?;
                if !style.is_empty() && style != "." {
                    req.insert("plot_style".into(), style.into());
                }
            }
            let lineweights = q.yes_no(
                crate::t!("-PLOT  Plot with lineweights? [Yes/No] <Yes>:").into_owned(),
                true,
            )?;
            req.insert("lineweights".into(), lineweights.into());
            if model {
                q.keyword(
                    crate::t!(
                        "-PLOT  Enter shade plot setting [As displayed/legacy Wireframe/legacy Hidden/Visual styles/Rendered] <As displayed>:"
                    )
                    .into_owned(),
                    Some("ASDISPLAYED"),
                    &[
                        ("As displayed", "ASDISPLAYED"),
                        ("legacy Wireframe", "WIREFRAME"),
                        ("legacy Hidden", "HIDDEN"),
                        ("Visual styles", "VISUALSTYLES"),
                        ("Rendered", "RENDERED"),
                    ],
                )?;
            } else {
                for prompt in [
                    "-PLOT  Scale lineweights with plot scale? [Yes/No] <No>:",
                    "-PLOT  Plot paper space first? [Yes/No] <No>:",
                    "-PLOT  Hide paperspace objects? [Yes/No] <No>:",
                ] {
                    q.yes_no(crate::t!(prompt).into_owned(), false)?;
                }
            }
        }
        let lower = device.to_ascii_lowercase();
        let ext = if lower.contains("svg") { "svg" } else { "pdf" };
        let to_file = lower.contains("pdf")
            || lower.contains("svg")
            || q.yes_no(
                crate::t!("-PLOT  Write the plot to a file [Yes/No] <N>:").into_owned(),
                false,
            )?;
        if to_file {
            let safe: String = layout
                .chars()
                .map(|c| {
                    if c.is_alphanumeric() || c == '-' {
                        c
                    } else {
                        '_'
                    }
                })
                .collect();
            let file = format!("{}-{safe}.{ext}", d.stem);
            let path = q.text(
                crate::t!("-PLOT  Enter file name <%{name}>:", name = file).into_owned(),
                Some(file.clone()),
            )?;
            req.insert("path".into(), path.into());
        }
        q.yes_no(
            crate::t!("-PLOT  Save changes to page setup [Yes/No]? <N>").into_owned(),
            false,
        )?;
        if !q.yes_no(
            crate::t!("-PLOT  Proceed with plot [Yes/No] <Y>:").into_owned(),
            true,
        )? {
            return Ok(PromptStep::Finish);
        }
        Ok(PromptStep::Run(format!(
            "-PLOT {}",
            serde_json::Value::Object(req)
        )))
    })
}

#[cfg(not(target_arch = "wasm32"))]
fn parse_xy(text: &str) -> Option<[f64; 2]> {
    let (x, y) = text.split_once(',')?;
    Some([x.trim().parse().ok()?, y.trim().parse().ok()?])
}

impl OpenCADStudio {
    /// `-LAYER`, `-PURGE`, `-STYLE`, `-DIMSTYLE`, `-LAYOUT`, `-PLOT`: bare,
    /// they start the prompt sequence; with the answers they finish it.
    pub(super) fn dispatch_dash(&mut self, cmd: &str, i: usize) -> Option<Task<Message>> {
        let (verb, rest) = cmd.split_once(' ').unwrap_or((cmd, ""));
        let verb = if verb.eq_ignore_ascii_case("-LINETYPE") {
            "-LINETYPE"
        } else {
            verb
        };
        let start = |app: &mut Self, command: ScriptPromptCommand| {
            app.command_line.push_info(&command.prompt());
            app.command_line.set_step_options(command.options());
            app.tabs[i].active_cmd = Some(Box::new(command));
        };
        let args: Vec<String> = serde_json::from_str(rest).unwrap_or_default();
        let arg = |n: usize| args.get(n).map(String::as_str).unwrap_or("");
        let mut task = Task::none();
        match verb {
            "-LAYER" => {
                if !rest.is_empty() {
                    task = self.dash_layer(i, &args);
                }
                // -LAYER keeps asking for options until an empty Enter.
                let current = self.tabs[i]
                    .scene
                    .session.document
                    .header
                    .current_layer_name
                    .clone();
                start(
                    self,
                    ScriptPromptCommand::new("-LAYER", layer_flow(current)),
                );
            }
            "-LINETYPE" => {
                if rest.is_empty() {
                    start(self, ScriptPromptCommand::new("-LINETYPE", linetype_flow()))
                } else {
                    // A prompt run arrives as a JSON array, a typed line as words.
                    let args: Vec<String> =
                        serde_json::from_str(rest).unwrap_or_else(|_| split_quoted(rest));
                    task = self.dash_linetype(i, &args);
                }
            }
            "-PURGE" => {
                if rest.is_empty() {
                    start(self, ScriptPromptCommand::new("-PURGE", purge_flow()))
                } else {
                    if matches!(
                        arg(0),
                        "ALL"
                            | "BLOCKS"
                            | "LAYERS"
                            | "LINETYPES"
                            | "STYLES"
                            | "DIMSTYLES"
                            | "MLEADERSTYLES"
                            | "TABLESTYLES"
                            | "MLINESTYLES"
                            | "GROUPS"
                            | "MATERIALS"
                            | "REGAPPS"
                            | "ZEROLENGTH"
                            | "EMPTYTEXT"
                            | "ORPHANED"
                    ) {
                        return Some(self.dispatch_command(&format!("PURGE {} {}", arg(0), arg(1))));
                    }
                    // ponytail: detail view, plot and visual styles
                    // and shapes are not purged: their users are
                    // not all known to the drawing model (raw passthrough data
                    // can name them), so removing one could break the file. They
                    // answer so a script keeps going.
                    self.command_line
                        .push_output(crate::tf!("PURGE: {} are not purged yet.", arg(0)).as_ref());
                }
            }
            "-STYLE" => {
                if rest.is_empty() {
                    let doc = &self.tabs[i].scene.session.document;
                    let styles = doc
                        .text_styles
                        .iter()
                        .filter(|style| !style.name.is_empty())
                        .map(|style| StyleDefaults {
                            name: style.name.clone(),
                            font: if !style.true_type_font.trim().is_empty() {
                                style.true_type_font.trim().to_string()
                            } else if style.big_font_file.trim().is_empty() {
                                style.font_file.clone()
                            } else {
                                format!("{},{}", style.font_file, style.big_font_file)
                            },
                            height: style.height,
                            width: style.width_factor,
                            oblique: style.oblique_angle.to_degrees(),
                            annotative: style.annotative,
                            true_type: !style.true_type_font.trim().is_empty(),
                            orientation: crate::scene::annotative::text_style_orientation(
                                doc,
                                style.handle,
                            ),
                        })
                        .collect();
                    let fonts = crate::ui::font_picker::catalogue(doc, false)
                        .into_iter()
                        .filter(|entry| entry.missing.is_none())
                        .map(|entry| match entry.choice {
                            crate::ui::font_picker::FontChoice::Stroke(file) => {
                                let file = file.to_ascii_lowercase();
                                file.strip_suffix(".shx").unwrap_or(&file).to_string()
                            }
                            crate::ui::font_picker::FontChoice::TrueType(family) => {
                                family.to_ascii_lowercase()
                            }
                            crate::ui::font_picker::FontChoice::StyleDefault => String::new(),
                        })
                        .filter(|name| !name.is_empty())
                        .collect();
                    let context = StyleFlowContext {
                        current: doc.header.current_text_style_name.clone(),
                        styles,
                        fonts,
                    };
                    start(
                        self,
                        ScriptPromptCommand::new("-STYLE", style_flow(context)),
                    );
                } else {
                    self.dash_style(i, &args);
                }
            }
            "-DIMSTYLE" => {
                if rest.is_empty() {
                    self.push_current_dimstyle(i);
                    let doc = &self.tabs[i].scene.session.document;
                    let current = doc.header.current_dimstyle_name.clone();
                    let existing = doc.dim_styles.iter().map(|s| s.name.clone()).collect();
                    let flow = dimstyle_flow(current, existing);
                    start(self, ScriptPromptCommand::new("-DIMSTYLE", flow));
                } else {
                    // A prompt run arrives as a JSON array, the typed write
                    // form of VARIABLES as words.
                    let args: Vec<String> = serde_json::from_str(rest).unwrap_or_else(|_| {
                        let mut words = split_quoted(rest);
                        if let Some(option) = words.first_mut() {
                            *option = "VARIABLES".to_string();
                        }
                        words
                    });
                    let arg = |n: usize| args.get(n).map(String::as_str).unwrap_or("");
                    self.dash_dimstyle(i, &args);
                    // After a new style from ANnotative the options come again.
                    if arg(0) == "ANNOTATIVE" {
                        self.push_current_dimstyle(i);
                        let doc = &self.tabs[i].scene.session.document;
                        let current = doc.header.current_dimstyle_name.clone();
                        let existing = doc.dim_styles.iter().map(|s| s.name.clone()).collect();
                        let flow = dimstyle_flow(current, existing);
                        start(self, ScriptPromptCommand::new("-DIMSTYLE", flow));
                    }
                }
            }
            "-LAYOUT" | "LAYOUT" => {
                if rest.is_empty() {
                    let current = self.tabs[i].scene.session.current_layout.clone();
                    let next = Self::next_layout_name(&self.tabs[i].scene.layout_names());
                    start(
                        self,
                        ScriptPromptCommand::new("-LAYOUT", layout_flow(current, next)),
                    );
                } else {
                    // A prompt run arrives as a JSON array, a typed line (the
                    // menu's LAYOUT T) as words.
                    let args: Vec<String> =
                        serde_json::from_str(rest).unwrap_or_else(|_| split_quoted(rest));
                    return Some(self.dash_layout(i, &args));
                }
            }
            // The web plots through the PLOT dialog's download.
            #[cfg(target_arch = "wasm32")]
            "-PLOT" => {
                return Some(Task::done(Message::Plot(
                    crate::ui::window::plot::PlotMsg::DialogOpen,
                )))
            }
            #[cfg(not(target_arch = "wasm32"))]
            "-PLOT" if rest.is_empty() => {
                let stem = self.tabs[i]
                    .current_path
                    .as_ref()
                    .map(|path| path.with_extension("").to_string_lossy().into_owned())
                    .unwrap_or_else(|| self.tabs[i].tab_title.clone());
                let defaults = PlotDefaults {
                    layout: self.tabs[i].scene.session.current_layout.clone(),
                    stem,
                    paper: self.plot_ui.plot_dialog.paper.clone(),
                    orientation: self.plot_ui.plot_dialog.orientation.clone(),
                    style: self.plot_ui.plot_dialog.style_name.clone(),
                };
                start(self, ScriptPromptCommand::new("-PLOT", plot_flow(defaults)));
            }
            #[cfg(not(target_arch = "wasm32"))]
            "-PLOT" => self.dash_plot(rest),
            _ => return None,
        }
        // A repeated Enter starts the command over, not its last answers.
        Some(Task::batch([task, self.finish_dispatch(verb)]))
    }

    /// The document's layers named by a comma-separated, wildcard list;
    /// a plain name that matches nothing is reported.
    pub(in crate::app) fn listed_layers(&mut self, i: usize, list: &str) -> Vec<String> {
        let names = crate::app::layer_filters::expand_layer_list(
            self.tabs[i].scene.session.document.layers.iter(),
            &self.layer_manager.layer_filters,
            list,
        );
        if names.is_empty() {
            self.command_line
                .push_error(crate::tf!("LAYER: '{}' not found.", list).as_ref());
        }
        names
    }

    /// Change `names` as one undo step and repaint what the change touches.
    pub(in crate::app) fn edit_layers(
        &mut self,
        i: usize,
        label: &str,
        names: &[String],
        edit: impl Fn(&mut document::tables::Layer),
    ) {
        if names.is_empty() {
            return;
        }
        let undo = self.begin_layer_undo(i, label, names);
        for name in names {
            if let Some(layer) = self.tabs[i].scene.session.document.layers.get_mut(name) {
                edit(layer);
            }
        }
        self.tabs[i].scene.invalidate_layer_visibility(names);
        self.tabs[i].scene.invalidate_layer_dependencies(names);
        self.tabs[i].dirty = true;
        self.commit_layer_undo(i, undo);
        self.refresh_layer_panel();
    }

    /// Give the layers `names` the named plot style `style`, adding the
    /// name to the drawing's plot style names when it lacks it (one undo
    /// step). A drawing that plots by colour has no named styles to give.
    pub(in crate::app) fn set_layers_plot_style(&mut self, i: usize, names: &[String], style: &str) {
        let doc = &mut self.tabs[i].scene.session.document;
        if doc.header.plotstyle_mode {
            self.command_line.push_error(
                crate::t!("This drawing uses color-dependent plot styles.").as_ref(),
            );
            return;
        }
        let Some(handle) = crate::app::properties::ensure_plot_style_entry(doc, style) else {
            return;
        };
        let stored = if style.eq_ignore_ascii_case("Normal") {
            String::new()
        } else {
            style.to_string()
        };
        self.edit_layers(i, "LAYER PLOTSTYLE", names, move |layer| {
            layer.plotstyle_handle = handle;
            layer.plot_style.clone_from(&stored);
        });
    }

    /// Add the layers in `list` that do not exist yet (one undo step).
    fn create_layers(&mut self, i: usize, list: &str) {
        let doc = &self.tabs[i].scene.session.document;
        let mut refused = Vec::new();
        let new: Vec<String> = list
            .split(',')
            .map(str::trim)
            .filter(|name| !name.is_empty() && !doc.layers.contains(name))
            .filter_map(|name| {
                crate::app::symbol_names::validated_layer_name(name)
                    .map_err(|reason| refused.push(reason))
                    .ok()
            })
            .collect();
        for reason in refused {
            self.command_line.push_error(&format!("LAYER: {reason}."));
        }
        if new.is_empty() {
            return;
        }
        let undo = self.begin_layer_undo(i, "LAYER NEW", &new);
        for name in &new {
            let mut layer = document::tables::Layer::new(name);
            // A layer needs a real handle or a DWG save drops it (#67).
            layer.handle = self.tabs[i].scene.session.document.allocate_handle();
            let _ = self.tabs[i].scene.session.document.layers.add(layer);
            self.command_line
                .push_output(crate::tf!("LAYER: '{}' created.", name).as_ref());
        }
        self.tabs[i].dirty = true;
        self.commit_layer_undo(i, undo);
        self.refresh_layer_panel();
    }

    /// The answers of `-LINETYPE`. List, Load and Set are the `LINETYPE`
    /// options; Create, Delete and Rename go through the linetype service.
    fn dash_linetype(&mut self, i: usize, args: &[String]) -> Task<Message> {
        use crate::scene::linetype_service as service;
        let usage = |app: &mut Self| {
            app.command_line.push_error(
                crate::t!("Usage: -LINETYPE CREATE <name> [description] <pattern> | RENAME <old> <new> | DELETE <name> | EXPORT <names> <file> | SAVE <name> | RELOAD | LIST | LOAD [<names> [file]] | SET <name>").as_ref(),
            );
        };
        let option = args.first().map(|s| s.to_uppercase()).unwrap_or_default();
        let arg = |n: usize| args.get(n).map(String::as_str).unwrap_or("");
        let report = |app: &mut Self, error: service::LinetypeError| {
            app.command_line.push_error(&format!("-LINETYPE: {error}"));
        };
        match (option.as_str(), args.len()) {
            ("?" | "LIST", 1) => return self.dispatch_command("LINETYPE LIST"),
            ("L" | "LOAD", 1) => return self.dispatch_command("LINETYPE LOAD"),
            ("L" | "LOAD", 2 | 3) => self.dash_linetype_load(i, arg(1), arg(2)),
            ("E" | "EXPORT", 3) => self.dash_linetype_export(i, arg(1), arg(2), false),
            ("SA" | "SAVE", 2) => self.dash_linetype_save(i, arg(1)),
            ("REL" | "RELOAD", 1) => self.dash_linetype_reload(),
            ("S" | "SET", 2) => {
                return self.dispatch_command(&format!("LINETYPE SET \"{}\"", arg(1)));
            }
            ("C" | "CREATE", 3 | 4) => {
                let (description, pattern_text) = if args.len() == 4 {
                    (arg(2), arg(3))
                } else {
                    ("", arg(2))
                };
                let Some(pattern) = parse_linetype_pattern(pattern_text) else {
                    self.command_line.push_error(
                        crate::tf!("-LINETYPE: \"{pattern_text}\" is not a list of lengths.")
                            .as_ref(),
                    );
                    return Task::none();
                };
                let document = &self.tabs[i].scene.session.document;
                match service::plan_create(document, arg(1), description, &pattern) {
                    Err(error) => report(self, error),
                    Ok(linetype) => {
                        let name = linetype.name.clone();
                        self.push_undo_snapshot(i, "LINETYPE");
                        match service::apply_create(&mut self.tabs[i].scene.session.document, linetype) {
                            Err(error) => {
                                self.discard_last_undo_entry(i);
                                report(self, error);
                            }
                            Ok(_) => {
                                self.command_line.push_output(
                                    crate::tf!("Linetype \"{name}\" created.").as_ref(),
                                );
                                self.finish_linetype_change(i, &[name]);
                            }
                        }
                    }
                }
            }
            ("R" | "RENAME", 3) => {
                let document = &self.tabs[i].scene.session.document;
                match service::plan_rename(document, arg(1), arg(2)) {
                    Err(error) => report(self, error),
                    Ok(rename) => {
                        self.push_undo_snapshot(i, "LINETYPE");
                        match service::apply_rename(&mut self.tabs[i].scene.session.document, &rename) {
                            Err(error) => {
                                self.discard_last_undo_entry(i);
                                report(self, error);
                            }
                            Ok(_) => {
                                let (old, new) = (rename.old, rename.new);
                                self.command_line.push_output(
                                    crate::tf!("Linetype \"{old}\" renamed to \"{new}\".").as_ref(),
                                );
                                self.finish_linetype_change(i, &[old, new]);
                            }
                        }
                    }
                }
            }
            ("D" | "DELETE", 2) => {
                let document = &self.tabs[i].scene.session.document;
                match service::plan_delete(document, arg(1)) {
                    Err(error) => report(self, error),
                    Ok(linetype) => {
                        self.push_undo_snapshot(i, "LINETYPE");
                        service::apply_delete(&mut self.tabs[i].scene.session.document, &linetype);
                        let name = linetype.name;
                        self.command_line
                            .push_output(crate::tf!("Linetype \"{name}\" deleted.").as_ref());
                        self.finish_linetype_change(i, &[name]);
                    }
                }
            }
            _ => usage(self),
        }
        Task::none()
    }

    /// `-LINETYPE LOAD <names> [file]`: add the linetypes `names` (a comma
    /// list, wildcards allowed) from a `.lin` file without a file dialog, so
    /// scripts and LISP `command` calls can load them. A file that is not
    /// found (or none given) reads the program's own linetype library. A
    /// linetype the drawing has already keeps its definition.
    fn dash_linetype_load(&mut self, i: usize, names: &str, file: &str) {
        use crate::io::linetypes;
        let file = file.trim().trim_matches('"');
        let mut source = None;
        let mut lin_dir = None;
        if !file.is_empty() && !cfg!(target_arch = "wasm32") {
            let mut path = std::path::PathBuf::from(file);
            if path.extension().is_none() {
                path.set_extension("lin");
            }
            let mut candidates = vec![path.clone()];
            if path.is_relative() {
                if let Some(dir) = self.tabs[i].current_path.as_ref().and_then(|p| p.parent()) {
                    candidates.insert(0, dir.join(&path));
                }
            }
            for candidate in candidates {
                if let Ok(text) = std::fs::read_to_string(&candidate) {
                    lin_dir = candidate.parent().map(std::path::Path::to_path_buf);
                    source = Some(text);
                    break;
                }
            }
            if source.is_none() {
                self.command_line.push_info(
                    crate::tf!("-LINETYPE: \"{file}\" not found; using the program's linetype library.")
                        .as_ref(),
                );
            }
        }
        let source = source.unwrap_or_else(linetypes::catalog_source);
        let patterns: Vec<&str> = names
            .split(',')
            .map(str::trim)
            .filter(|n| !n.is_empty())
            .collect();
        let offered: Vec<String> = linetypes::source_entries(&source)
            .into_iter()
            .map(|(name, _, _)| name)
            .collect();
        let document = &self.tabs[i].scene.session.document;
        let mut wanted = Vec::new();
        for pattern in &patterns {
            let found: Vec<&String> = offered
                .iter()
                .filter(|name| crate::wildcard::wildcard_match(name, pattern))
                .collect();
            if found.is_empty() {
                self.command_line.push_error(
                    crate::tf!("-LINETYPE: linetype \"{pattern}\" not found in the file.").as_ref(),
                );
            }
            for name in found {
                if document.line_types.contains(name) {
                    self.command_line.push_info(
                        crate::tf!("Linetype \"{name}\" is already loaded.").as_ref(),
                    );
                } else if !wanted.contains(name) {
                    wanted.push(name.clone());
                }
            }
        }
        if wanted.is_empty() {
            return;
        }
        self.push_undo_snapshot(i, "LINETYPE");
        let added = linetypes::populate_document_named(
            &mut self.tabs[i].scene.session.document,
            &source,
            lin_dir.as_deref(),
            &wanted,
        );
        if added == 0 {
            self.discard_last_undo_entry(i);
        } else {
            self.finish_linetype_change(i, &wanted);
        }
        self.command_line
            .push_output(crate::tf!("{added} linetype(s) loaded.").as_ref());
    }

    /// Whether this build can reach a folder; says so when it cannot.
    fn linetype_files_available(&mut self) -> bool {
        let available = !cfg!(target_arch = "wasm32");
        if !available {
            self.command_line.push_error(
                crate::t!("-LINETYPE: this option needs the desktop program.").as_ref(),
            );
        }
        available
    }

    /// One line per reason for what was left out, and for what other programs
    /// may refuse in what was written.
    fn report_lin_output(&mut self, output: &crate::io::linetypes::writer::LinOutput) {
        fn grouped<R: Copy + PartialEq>(items: &[(String, R)]) -> Vec<(R, String)> {
            let mut groups: Vec<(R, Vec<&str>)> = Vec::new();
            for (name, reason) in items {
                match groups.iter_mut().find(|(known, _)| known == reason) {
                    Some((_, names)) => names.push(name),
                    None => groups.push((*reason, vec![name])),
                }
            }
            groups
                .into_iter()
                .map(|(reason, names)| (reason, names.join(", ")))
                .collect()
        }
        for (reason, names) in grouped(&output.skipped) {
            let reason = reason.label();
            self.command_line
                .push_info(crate::tf!("Skipped {names}: {reason}.").as_ref());
        }
        for (warning, names) in grouped(&output.warnings) {
            let warning = warning.label();
            self.command_line
                .push_info(crate::tf!("Warning: other programs may refuse {names}: {warning}.").as_ref());
        }
    }

    /// `overwrite` only when the user already agreed to replace the file (the
    /// save dialog asks); a typed path never replaces an existing file.
    pub(in crate::app) fn dash_linetype_export(
        &mut self,
        i: usize,
        names: &str,
        file: &str,
        overwrite: bool,
    ) {
        use crate::io::linetypes::writer;
        if !self.linetype_files_available() {
            return;
        }
        let mut path = std::path::PathBuf::from(file);
        if path.extension().is_none() {
            path.set_extension("lin");
        }
        let shown = path.display().to_string();
        if !overwrite && path.exists() {
            self.command_line.push_error(
                crate::tf!("-LINETYPE: {shown} already exists. Choose another file name.")
                    .as_ref(),
            );
            return;
        }
        let document = &self.tabs[i].scene.session.document;
        let wanted: Vec<_> = document
            .line_types
            .iter()
            .filter(|linetype| listed(&linetype.name, names))
            .collect();
        let output = writer::write_linetypes(document, wanted);
        self.report_lin_output(&output);
        if output.written.is_empty() {
            self.command_line.push_error(
                crate::t!("-LINETYPE: none of the named linetypes can be written.").as_ref(),
            );
            return;
        }
        match writer::write_atomic(&path, &output.text) {
            Ok(()) => {
                let count = output.written.len();
                self.command_line
                    .push_output(crate::tf!("Wrote {count} linetype(s) to {shown}.").as_ref());
            }
            Err(reason) => self
                .command_line
                .push_error(crate::tf!("-LINETYPE: could not write {shown}: {reason}").as_ref()),
        }
    }

    pub(in crate::app) fn dash_linetype_save(&mut self, i: usize, name: &str) {
        use crate::io::linetypes::{catalog_has, writer};
        if !self.linetype_files_available() {
            return;
        }
        let Some(path) = writer::library_path() else {
            self.command_line.push_error(
                crate::t!("-LINETYPE: this option needs the desktop program.").as_ref(),
            );
            return;
        };
        let document = &self.tabs[i].scene.session.document;
        match writer::save_definition(&path, document, name, catalog_has) {
            Ok(output) => {
                self.report_lin_output(&output);
                self.command_line
                    .push_output(crate::tf!("Linetype \"{name}\" saved to your library.").as_ref());
                self.refresh_linetype_catalog();
            }
            Err(writer::SaveError::NotFound) => {
                let error = crate::scene::linetype_service::LinetypeError::NotFound(name.into());
                self.command_line.push_error(&format!("-LINETYPE: {error}"));
            }
            Err(writer::SaveError::Skipped(reason)) => {
                let reason = reason.label();
                self.command_line.push_error(
                    crate::tf!("-LINETYPE: \"{name}\" cannot be saved: {reason}.").as_ref(),
                );
            }
            Err(writer::SaveError::Reserved) => self.command_line.push_error(
                crate::tf!("-LINETYPE: the built-in catalog or another library file already defines \"{name}\".").as_ref(),
            ),
            Err(writer::SaveError::Io(reason)) => {
                let shown = path.display().to_string();
                self.command_line.push_error(
                    crate::tf!("-LINETYPE: could not write {shown}: {reason}").as_ref(),
                );
            }
        }
    }

    pub(in crate::app) fn dash_linetype_reload(&mut self) {
        if !self.linetype_files_available() {
            return;
        }
        self.refresh_linetype_catalog();
        self.command_line
            .push_output(crate::t!("Linetype library reloaded.").as_ref());
    }

    /// Reread the library, and redraw what might have used the old catalog.
    fn refresh_linetype_catalog(&mut self) {
        crate::io::linetypes::refresh_catalog();
        for tab in &mut self.tabs {
            tab.scene.bump_geometry();
        }
        self.sync_ribbon_layers();
    }

    fn finish_linetype_change(&mut self, i: usize, names: &[String]) {
        self.tabs[i].dirty = true;
        self.tabs[i].scene.invalidate_linetype_dependencies(names);
        self.sync_ribbon_layers();
        self.sync_ribbon_from_selection();
    }

    fn dash_layer(&mut self, i: usize, args: &[String]) -> Task<Message> {
        let arg = |n: usize| args.get(n).cloned().unwrap_or_default();
        let current = self.tabs[i]
            .scene
            .session.document
            .header
            .current_layer_name
            .clone();
        match arg(0).as_str() {
            "?" => {
                let info: Vec<String> = self.tabs[i]
                    .scene
                    .session.document
                    .layers
                    .iter()
                    .filter(|layer| listed(&layer.name, &arg(1)))
                    .map(|layer| {
                        let state = if layer.flags.frozen {
                            "frozen"
                        } else if layer.flags.off {
                            "off"
                        } else if layer.flags.locked {
                            "locked"
                        } else {
                            "on"
                        };
                        format!("{}({})", layer.name, state)
                    })
                    .collect();
                self.command_line
                    .push_output(crate::tf!("Layers: {}", info.join(", ")).as_ref());
            }
            "MAKE" => {
                self.create_layers(i, &arg(1));
                if let Err(error) = self.set_current_layer_name(i, &arg(1)) {
                    self.command_line.push_error(&error);
                }
            }
            "SET" => {
                if self.tabs[i].scene.session.document.layers.contains(&arg(1)) {
                    let _ = self.set_current_layer_name(i, &arg(1));
                } else {
                    self.command_line
                        .push_error(crate::tf!("LAYER: '{}' not found.", arg(1)).as_ref());
                }
            }
            "NEW" => self.create_layers(i, &arg(1)),
            "RENAME" => {
                // Direct call: a name with spaces must not be re-split as text.
                self.rename_named_object(i, "LAYER", &arg(1), &arg(2));
            }
            "COLOR" => {
                let names = self.listed_layers(i, &arg(2));
                if let Some(color) = crate::ui::window::attman_dialog::parse_color(&arg(1)) {
                    self.edit_layers(i, "LAYER COLOR", &names, |layer| {
                        layer.color = color;
                        layer.color_name = None;
                        layer.book_name = None;
                    });
                }
            }
            "LTYPE" => {
                let linetype = self.tabs[i]
                    .scene
                    .session.document
                    .line_types
                    .iter()
                    .find(|lt| lt.name.eq_ignore_ascii_case(&arg(1)))
                    .map(|lt| lt.name.clone());
                let Some(linetype) = linetype else {
                    let name = arg(1);
                    self.command_line.push_error(
                        crate::tf!(
                            "LINETYPE: \"{name}\" is not loaded. Use LINETYPE LIST to see available linetypes."
                        )
                        .as_ref(),
                    );
                    return Task::none();
                };
                let names = self.listed_layers(i, &arg(2));
                self.edit_layers(i, "LAYER LINETYPE", &names, |layer| {
                    layer.line_type = linetype.clone()
                });
            }
            "LWEIGHT" => {
                let names = self.listed_layers(i, &arg(2));
                if let Some(weight) = crate::ui::window::attman_dialog::parse_lineweight(&arg(1)) {
                    self.edit_layers(i, "LAYER LINEWEIGHT", &names, |layer| {
                        layer.line_weight = weight
                    });
                }
            }
            "TRANSPARENCY" => {
                let value = arg(1);
                let Some(percent) = factor(&value) else {
                    self.command_line
                        .push_error(crate::t!("LAYER: transparency must be 0-100.").as_ref());
                    return Task::none();
                };
                if !(0.0..=100.0).contains(&percent) {
                    self.command_line
                        .push_error(crate::t!("LAYER: transparency must be 0-100.").as_ref());
                    return Task::none();
                }
                let transparency = document::types::Transparency::from_percent(percent / 100.0);
                let names = self.listed_layers(i, &arg(2));
                self.edit_layers(i, "LAYER TRANSPARENCY", &names, move |layer| {
                    layer.transparency = transparency
                });
            }
            "DESCRIPTION" => {
                let description = arg(1);
                let names = self.listed_layers(i, &arg(2));
                self.edit_layers(i, "LAYER DESCRIPTION", &names, move |layer| {
                    layer.description = description.clone()
                });
            }
            "MATERIAL" => {
                let name = arg(1);
                let material =
                    if name.is_empty() || name.eq_ignore_ascii_case("BYLAYER") {
                        document::Handle::NULL
                    } else {
                        let found = self.tabs[i].scene.session.document.objects.iter().find_map(
                            |(handle, object)| match object {
                                document::objects::ObjectType::Material(m)
                                    if m.name.eq_ignore_ascii_case(&name) =>
                                {
                                    Some(*handle)
                                }
                                _ => None,
                            },
                        );
                        let Some(handle) = found else {
                            self.command_line.push_error(
                                crate::tf!("LAYER: material '{}' not found.", name).as_ref(),
                            );
                            return Task::none();
                        };
                        handle
                    };
                let names = self.listed_layers(i, &arg(2));
                self.edit_layers(i, "LAYER MATERIAL", &names, move |layer| {
                    layer.material = material
                });
            }
            "PSTYLE" => {
                let style = arg(1);
                let style = if style.is_empty() || style.eq_ignore_ascii_case("NORMAL") {
                    String::new()
                } else {
                    style
                };
                let names = self.listed_layers(i, &arg(2));
                let style = if style.is_empty() { "Normal".to_string() } else { style };
                self.set_layers_plot_style(i, &names, &style);
            }
            "PLOT" => {
                let names = self.listed_layers(i, &arg(2));
                let plot = arg(1) == "PLOT";
                self.edit_layers(i, "LAYER PLOT/NOPLOT", &names, |layer| {
                    layer.is_plottable = plot
                });
            }
            option => {
                let mut names = self.listed_layers(i, &arg(1));
                if option == "FREEZE" && names.contains(&current) {
                    self.command_line.push_error(
                        crate::tf!(
                            "Cannot freeze layer \"{}\". It is the CURRENT layer.",
                            current
                        )
                        .as_ref(),
                    );
                    names.retain(|name| name != &current);
                }
                let edit: fn(&mut document::tables::Layer) = match option {
                    "ON" => document::tables::Layer::turn_on,
                    "OFF" => document::tables::Layer::turn_off,
                    "FREEZE" => document::tables::Layer::freeze,
                    "THAW" => document::tables::Layer::thaw,
                    "LOCK" => document::tables::Layer::lock,
                    _ => document::tables::Layer::unlock,
                };
                let label = format!("LAYER {option}");
                self.edit_layers(i, &label, &names, edit);
            }
        }
        Task::none()
    }

    fn dash_style(&mut self, i: usize, args: &[String]) {
        let arg = |n: usize| args.get(n).cloned().unwrap_or_default();
        // A style is set with ten arguments; the list and the missing font
        // take fewer, so no style name is mistaken for them.
        match (arg(0).as_str(), args.len()) {
            ("?", 2 | 3) => {
                self.list_text_styles(i, &arg(1), arg(2).parse().unwrap_or(0));
                return;
            }
            ("FONT_MISSING", 1) => {
                self.command_line
                    .push_output(&trp!("text-style", "font-missing"));
                return;
            }
            _ => {}
        }
        let [name, font, height, width, oblique, backwards, upside_down, vertical, annotative, orientation] =
            std::array::from_fn(arg);
        // The style, its orientation flag and the current style are one undo
        // step.
        let before = self.capture_style_state(false);
        let dirty_before = self.tabs[i].dirty;
        let doc = &mut self.tabs[i].scene.session.document;
        if doc.text_styles.get(&name).is_none() {
            let mut style = document::tables::TextStyle::new(&name);
            style.handle = doc.allocate_handle();
            let _ = doc.text_styles.add(style);
        }
        let mut handle = document::Handle::NULL;
        if let Some(style) = doc.text_styles.get_mut(&name) {
            handle = style.handle;
            // The font as the dialog sets it: a TrueType family keeps its
            // face file, a stroke font its SHX file and big font.
            let mut draft = crate::app::text_style_draft::TextStyleDraft::load(style);
            let (main, big) = match font.split_once(',') {
                Some((main, big)) => (main.trim(), Some(big.trim())),
                None => (font.trim(), None),
            };
            match crate::ui::font_picker::FontChoice::of_name(main) {
                crate::ui::font_picker::FontChoice::TrueType(family)
                    if !shape_font(main) =>
                {
                    draft.pick_system_font(
                        // A stand-in only draws the font here; the style keeps
                        // the font that was asked for.
                        crate::scene::text::sysfont::own_family_name(&family).unwrap_or(family),
                    )
                }
                _ => {
                    draft.pick_stroke_font(crate::ui::font_picker::stroke_file(main));
                    draft.style.big_font_file = big
                        .filter(|big| !big.is_empty())
                        .map(crate::ui::font_picker::stroke_file)
                        .unwrap_or_default();
                }
            }
            *style = draft.resolved();
            style.is_shape_file = false;
            style.height = crate::entities::common::parse_typed_length(&height).unwrap_or(0.0);
            style.width_factor = factor(&width).unwrap_or(1.0);
            style.oblique_angle =
                crate::entities::common::parse_typed_angle(&oblique).unwrap_or(0.0);
            style.flags.backward = backwards == "Y";
            style.flags.upside_down = upside_down == "Y";
            style.is_vertical = vertical == "Y";
            style.annotative = annotative == "Y";
        }
        crate::scene::annotative::set_text_style_orientation(
            doc,
            handle,
            annotative == "Y" && orientation == "Y",
        );
        doc.header.current_text_style_name = name.clone();
        self.tabs[i].dirty = true;
        self.tabs[i].scene.invalidate_text_style_dependencies(&name);
        let after = self.capture_style_state(false);
        self.commit_style_undo(i, before, after, Vec::new(), dirty_before, None);
        let _ = self.apply_ribbon_style_changed(crate::modules::StyleKey::TextStyle, name.clone());
        self.command_line
            .push_output(&trp!("text-style", "now-current", name = name));
    }

    /// -STYLE `?`: the styles matching `pattern`, then the current style,
    /// from line `from` on. The list stops every 22 lines (even inside a
    /// style's lines) at "Press ENTER to continue:", whose answer lists on.
    fn list_text_styles(&mut self, i: usize, pattern: &str, from: usize) {
        let doc = &self.tabs[i].scene.session.document;
        let mut styles: Vec<&document::tables::TextStyle> = doc
            .text_styles
            .iter()
            .filter(|style| !style.name.is_empty() && listed(&style.name, pattern))
            .collect();
        styles.sort_by_key(|style| style.name.to_lowercase());
        let mut lines = vec![trp!("text-style", "list-title")];
        for style in styles {
            let head = trp!("text-style", "list-name", name = style.name.clone());
            let pad = 26usize.saturating_sub(head.chars().count()).max(2);
            let font = if style.true_type_font.trim().is_empty() {
                let files = if style.big_font_file.trim().is_empty() {
                    style.font_file.clone()
                } else {
                    format!("{}, {}", style.font_file, style.big_font_file)
                };
                trp!("text-style", "list-files", files = files)
            } else {
                trp!(
                    "text-style",
                    "list-typeface",
                    face = style.true_type_font.trim().to_string()
                )
            };
            lines.push(format!("{head}{}{font}", " ".repeat(pad)));
            lines.push(trp!(
                "text-style",
                "list-values",
                height = prompt_values::length(style.height),
                width = prompt_values::decimal(style.width_factor),
                oblique = prompt_values::angle(style.oblique_angle)
            ));
            let mut generation = Vec::new();
            if style.flags.backward {
                generation.push(trp!("text-style", "gen-backwards"));
            }
            if style.flags.upside_down {
                generation.push(trp!("text-style", "gen-upside-down"));
            }
            if style.is_vertical {
                generation.push(trp!("text-style", "gen-vertical"));
            }
            if generation.is_empty() {
                generation.push(trp!("text-style", "gen-normal"));
            }
            lines.push(trp!(
                "text-style",
                "list-generation",
                generation = generation.join(", ")
            ));
        }
        lines.push(trp!(
            "text-style",
            "current",
            name = doc.header.current_text_style_name.clone()
        ));
        const PAGE: usize = 22;
        let end = (from + PAGE).min(lines.len());
        for line in lines.get(from..end).unwrap_or_default() {
            self.command_line.push_output(line);
        }
        if end < lines.len() {
            let pattern = pattern.to_string();
            let next = end.to_string();
            let command = ScriptPromptCommand::new(
                "-STYLE",
                flow(move |q| {
                    q.text(trp!("text-style", "cmd-press-enter"), Some(String::new()))?;
                    run("-STYLE", &["?", &pattern, &next])
                }),
            );
            self.command_line.push_info(&command.prompt());
            self.command_line.set_step_options(command.options());
            self.tabs[i].active_cmd = Some(Box::new(command));
        }
    }

    /// "Current dimension style: X   Annotative: No".
    fn push_current_dimstyle(&mut self, i: usize) {
        let doc = &self.tabs[i].scene.session.document;
        let current = doc.header.current_dimstyle_name.clone();
        let annotative = crate::scene::annotative::dim_style_is_annotative(doc, &current);
        let yes_no = if annotative {
            crate::t!("Yes")
        } else {
            crate::t!("No")
        };
        self.command_line.push_info(
            crate::t!(
                "-DIMSTYLE  Current dimension style: %{name}   Annotative: %{annotative}",
                name = current,
                annotative = yes_no
            )
            .as_ref(),
        );
    }

    fn dash_dimstyle(&mut self, i: usize, args: &[String]) {
        let arg = |n: usize| args.get(n).cloned().unwrap_or_default();
        let name = arg(1);
        match arg(0).as_str() {
            // ANnotative: the current style saved under a new name, with the
            // annotative setting asked for, and made current.
            "ANNOTATIVE" => {
                self.dash_dimstyle(i, &["SAVE".to_string(), name.clone()]);
                let doc = &mut self.tabs[i].scene.session.document;
                if let Some(style) = doc.dim_styles.get_mut(&name) {
                    style.annotative = arg(2) == "1";
                    self.tabs[i].scene.invalidate_dim_style_dependencies(&name);
                }
            }
            // Apply: the picked dimensions take the current style and lose
            // their overrides.
            "APPLY" => {
                use crate::modules::draw::select::SelectObjectsCommand;
                let select = SelectObjectsCommand::with_prompt(
                    "-DIMSTYLE",
                    r#"-DIMSTYLE ["APPLY_PICKED"]"#,
                    "Select objects:",
                );
                self.command_line.push_info(&select.prompt());
                self.tabs[i].active_cmd = Some(Box::new(select));
            }
            "APPLY_PICKED" => {
                let scene = &self.tabs[i].scene;
                let handles: Vec<document::Handle> = scene
                    .selected_entities()
                    .into_iter()
                    .filter(|(handle, entity)| {
                        matches!(entity, document::EntityType::Dimension(_))
                            && !scene.is_layer_locked(*handle)
                    })
                    .map(|(handle, _)| handle)
                    .collect();
                if handles.is_empty() {
                    return;
                }
                let current = scene.session.document.header.current_dimstyle_name.clone();
                self.push_undo_snapshot(i, "DIMSTYLE APPLY");
                for &handle in &handles {
                    let doc = &mut self.tabs[i].scene.session.document;
                    if let Some(document::EntityType::Dimension(dimension)) =
                        doc.get_entity_mut(handle)
                    {
                        dimension.base_mut().style_name = current.clone();
                    }
                    crate::entities::dim_override::replace(doc, handle, Vec::new());
                }
                self.invalidate_property_targets(i, &handles);
                self.tabs[i].scene.session.deselect_all();
                self.tabs[i].dirty = true;
                self.refresh_properties();
            }
            // Restore from a picked dimension's style.
            "RESTORE_PICK" => {
                use crate::modules::draw::select::SelectObjectsCommand;
                let select = SelectObjectsCommand::with_prompt(
                    "-DIMSTYLE",
                    r#"-DIMSTYLE ["RESTORE_PICKED"]"#,
                    "Select dimension:",
                );
                self.command_line.push_info(&select.prompt());
                self.tabs[i].active_cmd = Some(Box::new(select));
            }
            "RESTORE_PICKED" => {
                let scene = &self.tabs[i].scene;
                let style = scene
                    .selected_entities()
                    .into_iter()
                    .find_map(|(_, entity)| match entity {
                        document::EntityType::Dimension(dimension) => {
                            Some(dimension.base().style_name.clone())
                        }
                        _ => None,
                    });
                self.tabs[i].scene.session.deselect_all();
                if let Some(style) = style {
                    self.dash_dimstyle(i, &["RESTORE".to_string(), style]);
                }
            }
            "SAVE" => {
                let doc = &self.tabs[i].scene.session.document;
                let current = doc.header.current_dimstyle_name.clone();
                let Some(mut style) = doc.dim_styles.get(&current).cloned() else {
                    self.command_line
                        .push_error(crate::tf!("DIMSTYLE: '{}' not found.", current).as_ref());
                    return;
                };
                // The variables changed since the style was made current are
                // part of what is saved.
                let changed = self.tabs[i].scene.annotation_edits.dim_overrides.as_ref();
                if let Some((_, values)) =
                    changed.filter(|(owner, _)| owner.eq_ignore_ascii_case(&current))
                {
                    crate::entities::dim_override::apply_pairs(&mut style, values);
                    // A text style override names its style by handle.
                    if let Some(text) =
                        doc.text_styles.iter().find(|text| text.handle == style.dimtxsty_handle)
                    {
                        style.dimtxsty = text.name.clone();
                    }
                }
                style.dimdli = crate::scene::creation_style::drawing_dimdli(doc);
                let undo =
                    self.begin_dim_style_undo(i, "DIMSTYLE SAVE", std::slice::from_ref(&name));
                let doc = &mut self.tabs[i].scene.session.document;
                match doc.dim_styles.get_mut(&name) {
                    Some(existing) => {
                        style.name = existing.name.clone();
                        style.handle = existing.handle;
                        *existing = style;
                    }
                    None => {
                        style.name = name.clone();
                        style.handle = doc.allocate_handle();
                        let _ = doc.dim_styles.add(style);
                    }
                }
                // They are the saved style's own values now.
                self.tabs[i].scene.annotation_edits.dim_overrides = None;
                self.tabs[i].dirty = true;
                self.tabs[i].scene.invalidate_dim_style_dependencies(&name);
                self.commit_dim_style_undo(i, undo);
                let _ = self.apply_ribbon_style_changed(crate::modules::StyleKey::DimStyle, name);
            }
            "RESTORE" => {
                let found = self.tabs[i]
                    .scene
                    .session.document
                    .dim_styles
                    .iter()
                    .find(|style| style.name.eq_ignore_ascii_case(&name))
                    .map(|style| style.name.clone());
                match found {
                    Some(found) => {
                        let _ =
                            self.on_ribbon_style_changed(crate::modules::StyleKey::DimStyle, found);
                        self.push_current_dimstyle(i);
                    }
                    None => self
                        .command_line
                        .push_error(crate::tf!("DIMSTYLE: '{}' not found.", name).as_ref()),
                }
            }
            "RENAME" => {
                let new_name = arg(2);
                if new_name.trim().is_empty() {
                    self.command_line.push_error(
                        crate::t!("Usage: -DIMSTYLE RENAME <old> <new>").as_ref(),
                    );
                    return;
                }
                let Some(old_name) = self
                    .tabs[i]
                    .scene
                    .session.document
                    .dim_styles
                    .iter()
                    .find(|style| style.name.eq_ignore_ascii_case(&name))
                    .map(|style| style.name.clone())
                else {
                    self.command_line.push_error(
                        crate::tf!("DIMSTYLE: '{}' not found.", name).as_ref(),
                    );
                    return;
                };
                if self
                    .tabs[i]
                    .scene
                    .session.document
                    .dim_styles
                    .iter()
                    .any(|style| style.name.eq_ignore_ascii_case(&new_name))
                {
                    self.command_line.push_error(
                        crate::tf!("DIMSTYLE: '{}' is already in use.", new_name).as_ref(),
                    );
                    return;
                }
                // Whole-document snapshot: the table rekey and the restyle of
                // the dimensions using the style land in one undo step.
                self.push_undo_snapshot(i, "DIMSTYLE RENAME");
                match self
                    .tabs[i]
                    .scene
                    .session.document
                    .dim_styles
                    .rename(&old_name, new_name.clone())
                {
                    Ok(()) => {
                        let restyle: Vec<document::Handle> = self.tabs[i]
                            .scene
                            .session.document
                            .entities()
                            .filter_map(|entity| match entity {
                                document::EntityType::Dimension(dimension)
                                    if dimension.base().style_name.eq_ignore_ascii_case(&old_name) =>
                                {
                                    Some(dimension.base().common.handle)
                                }
                                _ => None,
                            })
                            .collect();
                        let mut restyled = 0usize;
                        for handle in &restyle {
                            if let Some(document::EntityType::Dimension(dimension)) =
                                self.tabs[i].scene.session.document.get_entity_mut(*handle)
                            {
                                dimension.base_mut().style_name = new_name.clone();
                                restyled += 1;
                            }
                            self.tabs[i].scene.invalidate_dim_block_recorded(*handle);
                        }
                        if self.tabs[i]
                            .scene
                            .session.document
                            .header
                            .current_dimstyle_name
                            .eq_ignore_ascii_case(&old_name)
                        {
                            let _ = self.apply_ribbon_style_changed(
                                crate::modules::StyleKey::DimStyle,
                                new_name.clone(),
                            );
                        }
                        self.tabs[i].dirty = true;
                        self.tabs[i].scene.invalidate_dim_style_dependencies(&old_name);
                        self.tabs[i].scene.invalidate_dim_style_dependencies(&new_name);
                        self.command_line.push_output(
                            crate::tf!(
                                "DIMSTYLE: '{}' renamed to '{}'{}.",
                                old_name,
                                new_name,
                                if restyled > 0 {
                                    format!(", {restyled} dimension(s) restyled")
                                } else {
                                    String::new()
                                }
                            )
                            .as_ref(),
                        );
                    }
                    Err(error) => {
                        self.command_line.push_error(
                            crate::tf!("DIMSTYLE: {}.", error).as_ref(),
                        );
                    }
                }
            }
            "DELETE" => {
                let Some(style_name) = self
                    .tabs[i]
                    .scene
                    .session.document
                    .dim_styles
                    .iter()
                    .find(|style| style.name.eq_ignore_ascii_case(&name))
                    .map(|style| style.name.clone())
                else {
                    self.command_line.push_error(
                        crate::tf!("DIMSTYLE: '{}' not found.", name).as_ref(),
                    );
                    return;
                };
                let current = self.tabs[i]
                    .scene
                    .session.document
                    .header
                    .current_dimstyle_name
                    .clone();
                if style_name.eq_ignore_ascii_case(&current) {
                    self.command_line.push_error(
                        crate::tf!(
                            "DIMSTYLE: '{}' is the current style and cannot be deleted.",
                            current
                        )
                        .as_ref(),
                    );
                    return;
                }
                let in_use = self.tabs[i]
                    .scene
                    .session.document
                    .entities()
                    .filter(|entity| {
                        matches!(entity, document::EntityType::Dimension(dimension)
                            if dimension.base().style_name.eq_ignore_ascii_case(&style_name))
                    })
                    .count();
                if in_use > 0 {
                    self.command_line.push_error(
                        crate::tf!(
                            "DIMSTYLE: '{}' is used by {} dimension(s); delete those first.",
                            style_name,
                            in_use
                        )
                        .as_ref(),
                    );
                    return;
                }
                let pending = self.begin_dim_style_undo(
                    i,
                    "DIMSTYLE DELETE",
                    std::slice::from_ref(&style_name),
                );
                let _ = self.tabs[i].scene.session.document.dim_styles.remove(&style_name);
                self.commit_dim_style_undo(i, pending);
                self.tabs[i].dirty = true;
                self.tabs[i].scene.invalidate_dim_style_dependencies(&style_name);
                let _ =
                    self.apply_ribbon_style_changed(crate::modules::StyleKey::DimStyle, current);
                self.command_line.push_output(
                    crate::tf!("DIMSTYLE: '{}' deleted.", style_name).as_ref(),
                );
            }
            "VARIABLES" => {
                if args.len() >= 4 {
                    // Write form: VARIABLES <style> <var> <value>. The value
                    // goes through the shared variable table: name lookup,
                    // per-variable validation and an undo step.
                    let variable = arg(2).to_ascii_uppercase();
                    let Some(style_name) = self
                        .tabs[i]
                        .scene
                        .session.document
                        .dim_styles
                        .iter()
                        .find(|s| s.name.eq_ignore_ascii_case(&name))
                        .map(|s| s.name.clone())
                    else {
                        self.command_line.push_error(
                            crate::tf!("DIMSTYLE: '{}' not found.", name).as_ref(),
                        );
                        return;
                    };
                    let pending = self.begin_dim_style_undo(
                        i,
                        "DIMSTYLE VARIABLES",
                        std::slice::from_ref(&style_name),
                    );
                    let result = {
                        let doc = &mut self.tabs[i].scene.session.document;
                        // Owned lookup tables: the closures that resolve block
                        // and text-style names hold nothing borrowed from the
                        // document, so the style table can be borrowed mutably.
                        let block_names: std::collections::HashMap<String, (document::Handle, String)> =
                            doc.block_records
                                .iter()
                                .map(|record| (record.name.to_lowercase(), (record.handle, record.name.clone())))
                                .collect();
                        let text_style_names: std::collections::HashMap<String, (document::Handle, String)> =
                            doc.text_styles
                                .iter()
                                .map(|ts| (ts.name.to_lowercase(), (ts.handle, ts.name.clone())))
                                .collect();
                        let resolve_block = move |text: &str| block_names.get(&text.to_lowercase()).cloned();
                        let resolve_style = move |text: &str| text_style_names.get(&text.to_lowercase()).cloned();
                        let spacing = doc.dim_styles.get(&style_name).map(|s| s.dimdli);
                        let set = doc.dim_styles.get_mut(&style_name).map(|s| crate::app::dim_variables::set(
                                s,
                                &variable,
                                arg(3).trim(),
                                &resolve_block,
                                &resolve_style,
                            ));
                        if let Some(was) = spacing {
                            crate::scene::creation_style::follow_style_dimdli(doc, &style_name, was);
                        }
                        set
                    };
                    match result {
                        Some(Ok((_old, new_value))) => {
                            self.commit_dim_style_undo(i, pending);
                            self.tabs[i].dirty = true;
                            self.tabs[i].scene.invalidate_dim_style_dependencies(&style_name);
                            let _ = self.apply_ribbon_style_changed(
                                crate::modules::StyleKey::DimStyle,
                                style_name.clone(),
                            );
                            self.command_line.push_output(
                                crate::tf!(
                                    "DIMSTYLE: {} = {} in '{}'.",
                                    variable,
                                    new_value,
                                    style_name
                                )
                                .as_ref(),
                            );
                        }
                        Some(Err(reason)) => {
                            self.commit_dim_style_undo(i, pending);
                            self.command_line.push_error(
                                crate::tf!("DIMSTYLE: {}.", reason).as_ref(),
                            );
                        }
                        None => {
                            self.commit_dim_style_undo(i, pending);
                            self.command_line.push_error(
                                crate::tf!("DIMSTYLE: '{}' not found.", style_name).as_ref(),
                            );
                        }
                    }
                    return;
                }
                let doc = &self.tabs[i].scene.session.document;
                let Some(s) = doc.dim_styles.get(&name) else {
                    self.command_line
                        .push_error(crate::tf!("DIMSTYLE: '{}' not found.", name).as_ref());
                    return;
                };
                self.command_line.push_output(&s.name.clone());
                for line in crate::app::dim_variables::dump(s) {
                    self.command_line.push_output(&line);
                }
            }
            "COMPARE" => {
                let first_name = name.clone();
                let second_name = arg(2);
                if second_name.is_empty() {
                    self.command_line.push_error(
                        crate::t!("Usage: -DIMSTYLE COMPARE <first> <second>").as_ref(),
                    );
                    return;
                }
                let doc = &self.tabs[i].scene.session.document;
                let Some(first) = doc
                    .dim_styles
                    .iter()
                    .find(|s| s.name.eq_ignore_ascii_case(&first_name))
                    .cloned()
                else {
                    self.command_line.push_error(
                        crate::tf!("DIMSTYLE: '{}' not found.", first_name).as_ref(),
                    );
                    return;
                };
                let Some(second) = doc
                    .dim_styles
                    .iter()
                    .find(|s| s.name.eq_ignore_ascii_case(&second_name))
                    .cloned()
                else {
                    self.command_line.push_error(
                        crate::tf!("DIMSTYLE: '{}' not found.", second_name).as_ref(),
                    );
                    return;
                };
                let mut differences = 0;
                for variable in crate::app::dim_variables::DIM_VARIABLES {
                    let var = variable.name;
                    if let Some((first, second)) =
                        crate::app::dim_variables::difference(&first, &second, var)
                    {
                        differences += 1;
                        self.command_line.push_output(
                            crate::tf!(
                                "{} {} vs {}",
                                var,
                                first,
                                second
                            )
                            .as_ref(),
                        );
                    }
                }
                if differences == 0 {
                    self.command_line.push_output(
                        crate::tf!(
                            "DIMSTYLE: '{}' and '{}' are identical.",
                            first.name,
                            second.name
                        )
                        .as_ref(),
                    );
                }
            }
            _ => {
                let current = self.tabs[i]
                    .scene
                    .session.document
                    .header
                    .current_dimstyle_name
                    .clone();
                let names: Vec<String> = self.tabs[i]
                    .scene
                    .session.document
                    .dim_styles
                    .iter()
                    .filter(|style| listed(&style.name, &name))
                    .map(|style| {
                        if style.name.eq_ignore_ascii_case(&current) {
                            format!("{} (current)", style.name)
                        } else {
                            style.name.clone()
                        }
                    })
                    .collect();
                self.command_line
                    .push_output(crate::tf!("DimStyles: {}", names.join(", ")).as_ref());
            }
        }
    }

    fn dash_layout(&mut self, i: usize, args: &[String]) -> Task<Message> {
        let arg = |n: usize| args.get(n).cloned().unwrap_or_default();
        let layouts = self.tabs[i].scene.layout_names();
        // Layout names are matched without case, as typed in scripts.
        let find = |name: &str| {
            layouts
                .iter()
                .find(|l| l.eq_ignore_ascii_case(name))
                .cloned()
        };
        let missing = |app: &mut Self, name: &str| {
            app.command_line
                .push_error(crate::tf!("Layout '{}' does not exist", name).as_ref());
            Task::none()
        };
        let option = match arg(0).to_ascii_uppercase().as_str() {
            "C" => "COPY".to_string(),
            "D" => "DELETE".to_string(),
            "N" => "NEW".to_string(),
            "T" => "TEMPLATE".to_string(),
            "R" => "RENAME".to_string(),
            "S" => "SET".to_string(),
            "SA" => "SAVEAS".to_string(),
            other => other.to_string(),
        };
        match option.as_str() {
            "SAVEAS" => match find(&arg(1)).filter(|name| name != "Model") {
                Some(name) => self.save_layout_as_template(i, &name, &arg(2)),
                None => missing(self, &arg(1)),
            },
            "TEMPLATE" if arg(1).is_empty() => Task::perform(
                async {
                    let handle = crate::sys::file_dialog()
                        .set_title(crate::t!("Select Template").as_ref())
                        .add_filter(crate::t!("Drawing").as_ref(), &["dwt", "dwg", "dxf"])
                        .pick_file()
                        .await?;
                    Some(crate::sys::handle_path(&handle))
                },
                |path| match path {
                    Some(path) => Message::Command(format!(
                        "-LAYOUT {}",
                        serde_json::json!(["TEMPLATE", path.to_string_lossy(), "*"])
                    )),
                    None => Message::Noop,
                },
            ),
            "TEMPLATE" => self.insert_template_layouts(&arg(1), &arg(2)),
            "COPY" => match find(&arg(1)) {
                Some(source) => self.copy_layout_named(source, Some(arg(2))),
                None => missing(self, &arg(1)),
            },
            "DELETE" => match find(&arg(1)).filter(|name| name != "Model") {
                Some(name) => self.update(Message::Layout(LayoutMsg::Delete(name))),
                None => missing(self, &arg(1)),
            },
            "NEW" => self.create_layout_named(Some(arg(1)).filter(|name| !name.is_empty())),
            "RENAME" => match find(&arg(1)).filter(|name| name != "Model") {
                Some(old) => {
                    self.layout_ui.layout_rename_state = Some((old, arg(2)));
                    self.on_layout_rename_commit()
                }
                None => missing(self, &arg(1)),
            },
            "SET" => match find(&arg(1)) {
                Some(name) => self.on_layout_switch(name),
                None => missing(self, &arg(1)),
            },
            _ => {
                let list = format!("{}: {}", crate::t!("Layouts"), layouts.join(", "));
                self.command_line.push_output(&list);
                Task::none()
            }
        }
    }

    /// One sheet as a template: the drawing without its model and its other
    /// layouts, with all its styles, layers and blocks (#6444).
    fn save_layout_as_template(&mut self, i: usize, name: &str, file: &str) -> Task<Message> {
        #[cfg(target_arch = "wasm32")]
        {
            let _ = (i, name, file);
            self.command_line.push_error(crate::t!("Not available").as_ref());
            Task::none()
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            if self.lifecycle.read_only {
                self.command_line.push_error(
                    crate::t!("Read-only session (--read-only): saving is disabled.").as_ref(),
                );
                return Task::none();
            }
            if file.is_empty() && !self.lifecycle.headless {
                let layout = name.to_string();
                return Task::perform(
                    async move {
                        let handle = crate::sys::file_dialog()
                            .add_filter(crate::t!("Drawing Template (*.dwt)").as_ref(), &["dwt"])
                            .set_file_name(format!("{layout}.dwt"))
                            .save_file()
                            .await?;
                        Some((layout, crate::sys::handle_path(&handle)))
                    },
                    |picked| match picked {
                        Some((layout, path)) => Message::Command(format!(
                            "-LAYOUT {}",
                            serde_json::json!(["SAVEAS", layout, path.to_string_lossy()])
                        )),
                        None => Message::Noop,
                    },
                );
            }
            let mut path = std::path::PathBuf::from(file);
            if path.extension().is_none() {
                path.set_extension("dwt");
            }
            if file.is_empty() || !path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("dwt")) {
                self.command_line
                    .push_error(crate::t!("-LAYOUT: enter the name of a .dwt file.").as_ref());
                return Task::none();
            }
            let mut sheet = crate::scene::Scene::new();
            sheet.session.document = self.tabs[i].scene.session.document.clone();
            for other in sheet.layout_names() {
                if other != name && other != "Model" {
                    sheet.delete_layout(&other);
                }
            }
            let model = sheet.layout_block_handle("Model");
            let objects: Vec<document::Handle> = sheet
                .session
                .document
                .entities()
                .filter(|entity| entity.common().owner_handle == model)
                .map(|entity| entity.common().handle)
                .collect();
            for handle in objects {
                sheet.session.document.remove_entity(handle);
            }
            sheet.session.current_layout = name.to_string();
            sheet.sync_active_space_to_document();
            match crate::io::save(&sheet.session.document, &path) {
                Ok(()) => self
                    .command_line
                    .push_output(crate::tf!("Layout \"{name}\" saved to {}", path.display()).as_ref()),
                Err(error) => self.command_line.push_error(&format!("{}: {error}", path.display())),
            }
            Task::none()
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn dash_plot(&mut self, request: &str) {
        let Ok(request) = serde_json::from_str::<serde_json::Value>(request) else {
            return;
        };
        let Some(path) = request["path"].as_str().map(str::to_string) else {
            // ponytail: -PLOT writes files only; a printer job goes through PLOT.
            self.command_line.push_error(
                crate::t!("-PLOT sends to a file only; answer Yes to write the plot to a file.")
                    .as_ref(),
            );
            return;
        };
        match self.control_plot(&request) {
            Ok(_) => self
                .command_line
                .push_output(crate::tf!("Plot written to {}", path).as_ref()),
            Err(error) => self
                .command_line
                .push_error(error["error"].as_str().unwrap_or("plot failed")),
        }
    }
}

inventory::submit!(crate::app::commands::AppCommandFamily {
    order: 110,
    dispatch: |app, cmd, i| app.dispatch_dash(cmd, i),
});

#[cfg(test)]
mod tests {
    use crate::app::{Message, OpenCADStudio};

    /// Script lines in the reference prompt order run unchanged.
    #[test]
    fn reference_script_lines_run() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        for line in [
            "-LAYER M SCANTEST C 1 SCANTEST",
            "-LAYER N TMP1,TMP2 OFF TMP1",
            "-PURGE LA TMP2 N",
            "-STYLE ROMANS romans.shx 0 1 0 N N N",
            "-RENAME LA TMP1 KEEP",
        ] {
            let _ = app.update(Message::Script(crate::ui::messages::ScriptMsg::Line(line.into())));
            assert!(
                app.tabs[app.active_tab].active_cmd.is_none(),
                "{line} still asks"
            );
        }
        let doc = &app.tabs[app.active_tab].scene.session.document;
        let layer = doc.layers.get("SCANTEST").expect("-LAYER Make");
        assert_eq!(layer.color, document::types::Color::Index(1));
        assert_eq!(doc.header.current_layer_name, "SCANTEST");
        assert!(doc.layers.get("KEEP").is_some_and(|l| l.flags.off));
        assert!(doc.layers.get("TMP2").is_none(), "-PURGE by name");
        assert_eq!(
            doc.text_styles.get("ROMANS").unwrap().font_file,
            "romans.shx"
        );
        assert_eq!(doc.header.current_text_style_name, "ROMANS");
    }
}

#[cfg(test)]
mod typed_unit_tests {
    use super::*;

    #[test]
    fn a_linetype_pattern_and_a_factor_read_with_units() {
        let saved = crate::entities::common::unit_context();
        crate::entities::common::set_unit_context(crate::entities::common::UnitContext {
            insunits: 4,
            ..saved
        });
        let pattern = parse_linetype_pattern("1cm,-2.5mm,0");
        crate::entities::common::set_unit_context(saved);
        assert_eq!(pattern, Some(vec![10.0, -2.5, 0.0]));
        assert_eq!(factor("=100/4"), Some(25.0));
        assert_eq!(factor("2m"), None);
    }

    /// Architectural lengths to 1/4", angles in gradians.
    fn architectural() -> crate::entities::common::UnitContext {
        crate::entities::common::UnitContext {
            lunits: 4,
            luprec: 2,
            aunits: 2,
            auprec: 0,
            dimzin: 0,
            ..crate::entities::common::unit_context()
        }
    }

    /// -STYLE offers the height as a length, the width as a plain factor and
    /// the obliquing angle in the drawing's angle unit. Enter keeps the
    /// stored values, whatever the prompts show.
    #[test]
    fn style_defaults_follow_the_drawing_units() {
        use crate::command::CadCommand;
        let saved = crate::entities::common::unit_context();
        crate::entities::common::set_unit_context(architectural());
        let mut command = ScriptPromptCommand::new(
            "-STYLE",
            style_flow(StyleFlowContext {
                current: "NOTES".into(),
                styles: vec![StyleDefaults {
                    name: "NOTES".into(),
                    font: "txt".into(),
                    height: 18.0,
                    width: 1.5,
                    oblique: 9.0,
                    annotative: false,
                    orientation: false,
                    true_type: false,
                }],
                fonts: vec!["txt".into()],
            }),
        );
        command.on_enter();
        command.on_enter();
        let mut prompts = Vec::new();
        for _ in 0..3 {
            prompts.push(command.prompt());
            command.on_enter();
        }
        command.on_enter();
        command.on_enter();
        let last = command.on_enter();
        crate::entities::common::set_unit_context(saved);
        assert_eq!(
            prompts,
            [
                "-STYLE  Specify height of text or [Annotative] <1'-6\">:",
                "-STYLE  Specify width factor <1.50>:",
                "-STYLE  Specify obliquing angle <10g>:",
            ]
        );
        let crate::command::CmdResult::Dispatch(line) = last else {
            panic!("the last answer runs -STYLE");
        };
        assert!(
            line.starts_with(r#"-STYLE ["NOTES","txt","18","1.5","9"#),
            "{line}"
        );
    }

    /// The `?` list shows a style's values the way the prompts do.
    #[test]
    fn the_style_list_follows_the_drawing_units() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let doc = &mut app.tabs[i].scene.session.document;
        let style = doc.text_styles.get_mut("Standard").expect("Standard");
        style.height = 18.0;
        style.width_factor = 1.5;
        style.oblique_angle = 9f64.to_radians();
        let saved = crate::entities::common::unit_context();
        crate::entities::common::set_unit_context(architectural());
        app.list_text_styles(i, "Standard", 0);
        crate::entities::common::set_unit_context(saved);
        assert!(
            app.command_line.history.iter().any(|entry| entry
                .text
                .contains("Height: 1'-6\"  Width factor: 1.50  Obliquing angle: 10g")),
            "{:?}",
            app.command_line
                .history
                .iter()
                .map(|entry| entry.text.as_str())
                .collect::<Vec<_>>()
        );
    }
}
