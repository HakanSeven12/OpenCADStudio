//! Whole command lines: what is typed, scripted or sent by a program is split
//! into words, started and answered here.

use super::*;
use crate::ui::command_line::CommandLineMsg;

/// Commands that take their words on the line themselves; probing the verb
/// alone would open a window, ask a question or run something else first.
const WHOLE_LINE_COMMANDS: &[&str] = &[
    // Bare XREF opens the External References palette, so probing the
    // verb alone would open it (and refresh every entry) before the
    // argument form `XREF Reload A` runs.
    "BACKGROUND",
    "COLORSCHEME",
    "XREF",
    // `VIEW WINDOW <name> <x1,y1> <x2,y2>` takes its arguments in one line.
    "VIEW",
    // A path after OPEN / SAVEAS may hold spaces; it is one answer.
    "OPEN",
    "SAVEAS",
    // A calculator expression may hold spaces; it is one answer.
    "CAL",
    "QUICKCALC",
    "QC",
    // Bare TABLE opens the Insert Table window; `TABLE INSERTROW 2`
    // edits the selected table.
    "TABLE",
    // Attribute editing takes a handle and tag/value on one line
    // (`-ATTEDIT 20A TITLE new`); probing the verb alone would start
    // the reference pick instead.
    "-ATTEDIT",
    "ATTEDIT",
    // LAYERFILTER takes its whole argument list on one line, and
    // FILTER the name of a saved filter.
    "FILTER",
    // QSELECT takes its property, operator and value on one line; a
    // bare QSELECT still opens the dialog.
    "QSELECT",
    // DRAPEIMAGE takes where the image lies and its file on one line.
    "DRAPEIMAGE",
    // XPLODE takes its property overrides on one line.
    "XPLODE",
    // -SETBYLAYER takes its keyword list on one line.
    "-SETBYLAYER",
    // BLOCKREPLACE's picked pair arrives as one private apply line.
    "_BLOCKREPLACE_APPLY",
    // Bare LINETYPE opens the Linetype Manager, so probing the verb
    // alone would open it before `LINETYPE SET X` runs.
    "LINETYPE",
    "LT",
    // Bare IMPORT opens its window or asks for the file; `IMPORT /YUP
    // pole.stp` names it.
    "IMPORT",
    // -LINETYPE takes its option and quoted names on one line.
    "-LINETYPE",
    "LAYERFILTER",
    "-LAYERFILTER",
    "LAYERGROUP",
    "TOOLBAR",
    "-TOOLBAR",
    "WSCURRENT",
    "WSSAVE",
    // `OBJECTSCALE ADD|DELETE <scale>` names its scale on the same
    // line; a bare OBJECTSCALE asks for objects first.
    "OBJECTSCALE",
    // DIMUPDATE takes its KEEP / CLEAR answer on the same line.
    "DIMUPDATE",
    // TEXTMASK takes OFFSET <n> / OFF on the same line.
    "TEXTMASK",
    "-TEXTMASK",
    // TCIRCLE takes its shape, factor and sizing on the same line.
    "TCIRCLE",
    // PUBLISH <path> [sheets…] must not open the batch dialog first.
    "PUBLISH",
    "-PUBLISH",
    // VPORTS SAVE/RESTORE take their name on the same line.
    "VPORTS",
    "-VPORTS",
    // -PAGESETUP takes SAVE/APPLY/RENAME and names on one line.
    "-PAGESETUP",
    // XBIND takes its reference, symbol type and names on one line.
    "XBIND",
    "-XBIND",
    // -LAYERSTATE takes SAVE/RESTORE/EXPORT and names on one line.
    "-LAYERSTATE",
    // LAYERSTATE SAVE … must not probe the manager dialog first.
    "LAYERSTATE",
    "LAS",
    "LMAN",
    // VIEWTEMPLATE takes its step and names on one line; a bare one
    // opens the window.
    "VIEWTEMPLATE",
    // LAYTRANS takes its standards file and FROM=TO pairs on one line.
    "LAYTRANS",
    "-LAYTRANS",
    // ATTSYNC <block> names its block on the line; a bare ATTSYNC
    // still asks its [?/Name/Select] question.
    "ATTSYNC",
    // CELTYPE names its linetype on the same line.
    "CELTYPE",
    // COUNT C counts the preselection; probing the verb alone would
    // install the area-asking command and swallow the answer.
    "COUNT",
    // CREATECOMPOSITESURFACE takes its options and quoted names on one
    // line; a bare one opens the palette.
    "CREATECOMPOSITESURFACE",
    // EXTENDGRADE the same.
    "EXTENDGRADE",
    // ALIGNMENTREPORT the same.
    "ALIGNMENTREPORT",
    // SURFACEELEVATIONS the same.
    "SURFACEELEVATIONS",
    // SHRINKWRAP the same.
    "SHRINKWRAP",
    // SURFACEOFFSET the same.
    "SURFACEOFFSET",
    // CUTFILLMAP the same.
    "CUTFILLMAP",
    // CHANGEELEVATION the same.
    "CHANGEELEVATION",
    // SECTIONVOLUMES the same.
    "SECTIONVOLUMES",
    // SECTIONSHEETS the same.
    "SECTIONSHEETS",
    // POINTCLOUDCLASSIFY the same.
    "POINTCLOUDCLASSIFY",
    "STOCKPILEVOLUME",
    // 3DALIGN takes all its points on one line; the bare verb only
    // prints how to use it.
    "3DALIGN",
    "ALIGN3D",
];

/// The same, with or without the `_` or `.` a script writes before the verb.
const WHOLE_LINE_COMMANDS_PREFIXED: &[&str] = &[
    // IMAGEBIND takes ALL and the answer about the size on one line.
    "IMAGEBIND",
    // Probing LAYER first would print every layer before each option.
    "LAYER",
    "POINTCLOUDHIDE",
    "POINTCLOUDALIGN",
    "POINTCLOUDCOMPARE",
    "POINTCLOUDWEED",
];

/// Whether the command of a line of two words or more reads the whole line.
fn takes_whole_line(tokens: &[&str]) -> bool {
    let [verb, words @ ..] = tokens else {
        return false;
    };
    let is = |name: &str| verb.eq_ignore_ascii_case(name);
    let first = words.first().map(|word| word.to_ascii_uppercase()).unwrap_or_default();
    WHOLE_LINE_COMMANDS.iter().any(|name| is(name))
        || WHOLE_LINE_COMMANDS_PREFIXED
            .iter()
            .any(|name| verb.trim_start_matches(['_', '.']).eq_ignore_ascii_case(name))
        // `UNDO 3` is three steps; the bare verb already takes one back.
        // So does `UNDO Mark`: the word is an option, not the next command.
        || (is("UNDO")
            && (first.parse::<usize>().is_ok() || crate::app::commands::is_undo_option(&first)))
        // -DIMSTYLE takes its finished answers as a list, and the write
        // form of VARIABLES, `-DIMSTYLE VARIABLES ISO-25 DIMTXT 3.0`, on
        // one line. Anything else typed after it answers its prompts.
        || (is("-DIMSTYLE") && (first.starts_with('[') || dimstyle_write_form(words)))
        // SETVAR <name> [value] sets or queries a variable on one line; bare
        // SETVAR still opens the two-step prompt. What follows a value that
        // ends for certain is the next command, see `setvar_words`.
        || (is("SETVAR") && setvar_words(tokens).is_none())
        // `ANNOSCALE 1/2" = 1'-0"`: the scale has spaces in its name. After a
        // scale without spaces, CANNOSCALE leaves the rest to the next command.
        || ((is("ANNOSCALE") || is("CANNOSCALE"))
            && crate::scene::Scene::parse_scale_name_ratio(&words.join(" ")).is_some())
        // GROUP editing (`GROUP RENAME/ADD/REMOVE ...`) takes its names
        // and handles on one line; a bare `GROUP <name>` still creates a
        // group through the interactive command.
        || (is("GROUP")
            && matches!(first.as_str(), "LIST" | "?" | "RENAME" | "NAME" | "ADD" | "REMOVE"))
        // LAYOFF MODE INSTANT/BATCH changes how the next picks work.
        // Dispatch this form as a whole so its new pick prompt stays open.
        || (is("LAYOFF")
            && matches!(first.as_str(), "MODE" | "SETTINGS" | "INSTANT" | "BATCH"))
        // `SLICE [X|Y|Z] <value> [TOP|BOTTOM]` cuts at a world plane in
        // one line; probing the verb alone would start the interactive
        // SLICE and take X as an unknown option.
        || ((is("SLICE") || is("SL")) && slice_line_form(words))
        // `3DROTATE [X|Y|Z] <angle>` turns the selected solid in one
        // line; the interactive command would take X as its base point.
        || ((is("3DROTATE") || is("ROTATE3D")) && rotate3d_line_form(words))
}

impl OpenCADStudio {
    /// Process queued tokens buffered after a PAUSE (or `\`) until the queue is
    /// empty or another PAUSE / cancellation is encountered.
    pub(in crate::app) fn drain_pending_pause_tokens(&mut self, tab_idx: usize) -> Task<Message> {
        let Some(mut tokens) = self.tabs[tab_idx].pending_pause_tokens.take() else {
            return Task::none();
        };
        let mut tasks = Vec::new();
        while !tokens.is_empty() {
            if self.tabs[tab_idx].active_cmd.is_none() {
                break;
            }
            // A command that waits for a read takes the rest when it ends.
            if self.tabs[tab_idx]
                .active_cmd
                .as_ref()
                .is_some_and(|command| command.import_read().is_some_and(|c| c.waits_for_read()))
            {
                self.tabs[tab_idx].pending_pause_tokens = Some(tokens);
                break;
            }
            let token = tokens.remove(0);
            let trimmed = token.trim();
            if trimmed.eq_ignore_ascii_case("PAUSE") || trimmed == "\\" {
                self.tabs[tab_idx].pending_pause_tokens = Some(tokens);
                break;
            }
            if trimmed.is_empty()
                || trimmed.eq_ignore_ascii_case("ENTER")
                || trimmed.eq_ignore_ascii_case("RETURN")
                || trimmed == "\n"
            {
                tasks.push(self.feed_command(StepInput::Enter));
            } else if trimmed.eq_ignore_ascii_case("ESC")
                || trimmed.eq_ignore_ascii_case("ESCAPE")
                || trimmed.eq_ignore_ascii_case("CANCEL")
            {
                self.tabs[tab_idx].pending_pause_tokens = None;
                tasks.push(self.feed_command(StepInput::Escape));
                break;
            } else {
                tasks.push(self.feed_active_cmd(&token));
            }
        }
        Task::batch(tasks)
    }

    /// Run one whole command-line string. A single word or an inline-argument
    /// command (`PDMODE 3`, `LAYER Walls`, `UCS Z 90` pasted as one line)
    /// dispatches as-is; for a multi-token line whose first word starts an
    /// interactive tool (`LINE 0,0 10,10`) the first word starts the tool and the
    /// remaining tokens are fed as points / option keywords, then the command is
    /// terminated as if Enter were pressed. Shared by the GUI command line and
    /// the headless automation feeder so both behave identically.
    pub(in crate::app) fn run_command_line(&mut self, cmd: &str) -> Task<Message> {
        self.run_command_line_impl(cmd, true, true, false)
    }

    /// `run_command_line` for a caller that sends one command per call. A word
    /// the command never asked for is leftover input of *this* line, reported
    /// in `command_line.unconsumed`, rather than the next command: a caller
    /// sending `BEDIT CONSTTEST` means one command, and running `CONSTTEST` as
    /// its own command answers with a failure the caller never asked for.
    pub(in crate::app) fn run_one_command_line(&mut self, cmd: &str) -> Task<Message> {
        self.run_command_line_impl(cmd, true, false, false)
    }

    /// `run_command_line`, with the trailing Enter left off when `finish` is
    /// false: the line is one instalment and the tool stays at its next prompt
    /// for the following one. Only a plugin streaming a command feeds it that
    /// way; the command line and the automation feeder always finish.
    pub(in crate::app) fn run_command_line_streaming(
        &mut self,
        cmd: &str,
        finish: bool,
    ) -> Task<Message> {
        self.run_command_line_impl(cmd, finish, true, false)
    }

    /// Whether a script may run this command line: the one denylist every
    /// script route (plugin `run_command`, `execute_command`, plugin scripts)
    /// checks. The alias is resolved first, as the dispatcher does, so a
    /// user alias (`Q` for `QUIT`) cannot walk past it, and so are the lines
    /// of a command the user made.
    pub(in crate::app) fn check_script_command_allowed(&self, line: &str) -> Result<(), String> {
        self.check_script_line_allowed(line, &mut Vec::new())
    }

    /// `within`: the user's commands whose lines are being checked.
    fn check_script_line_allowed(
        &self,
        line: &str,
        within: &mut Vec<String>,
    ) -> Result<(), String> {
        fn normalize_script_verb(token: &str) -> String {
            let stripped = token.trim_start_matches(['\'', '_', '.']);
            let base = stripped.split(':').next().unwrap_or(stripped);
            base.to_ascii_uppercase()
        }

        fn check_denied_script_verb(verb: &str) -> Result<(), String> {
            const DENIED: &[&str] = &[
                "QUIT",
                "EXIT",
                "CLOSE",
                "CLOSEALL",
                "NEW",
                "QNEW",
                "OPEN",
                "OPEN_RECENT",
                "SAVE",
                "QSAVE",
                "SAVEAS",
                "SAVEALL",
                "RECOVER",
                "RECOVERALL",
                "DWGCONVERT",
                "-DWGCONVERT",
                "SCRIPT",
                "SCR",
                "RUNSCRIPT",
                "SCRIPTCOMMANDS",
            ];
            if DENIED.contains(&verb) || verb.starts_with("PY_") {
                Err(format!("the command {verb} cannot be run from a script"))
            } else {
                Ok(())
            }
        }

        let Some(raw_token) = line.split_whitespace().next() else {
            return Ok(());
        };
        let raw_verb = normalize_script_verb(raw_token);
        check_denied_script_verb(&raw_verb)?;
        if let Some(cmd) = self.typed_internal_step(line) {
            return Err(crate::tf!("Unknown command: {cmd}").to_string());
        }

        let stripped = raw_token.trim_start_matches(['\'', '_', '.']);
        let base = stripped.split(':').next().unwrap_or(stripped);
        let resolved = self
            .resolve_alias(base)
            .or_else(|| self.resolve_alias(stripped));
        let resolved_verb = resolved
            .as_deref()
            .and_then(|res| res.split_whitespace().next())
            .map(normalize_script_verb);
        if let Some(ref verb) = resolved_verb {
            check_denied_script_verb(verb)?;
        }

        let is_setvar = raw_verb.trim_start_matches('-') == "SETVAR"
            || resolved_verb
                .as_deref()
                .is_some_and(|v| v.trim_start_matches('-') == "SETVAR");
        if is_setvar {
            let second = resolved
                .as_deref()
                .and_then(|res| res.split_whitespace().nth(1))
                .or_else(|| line.split_whitespace().nth(1));
            if second.is_some_and(|arg| {
                arg.trim_start_matches(['\'', '_', '.'])
                    .eq_ignore_ascii_case("SCRIPTCOMMANDS")
            }) {
                return Err(
                    "the command SETVAR SCRIPTCOMMANDS cannot be run from a script".to_owned(),
                );
            }
        }
        if !within.contains(&raw_verb) {
            if let Some(rows) = self.user_command_rows(&raw_verb) {
                within.push(raw_verb);
                for row in rows {
                    // Any word of a row may start the next command.
                    let mut rest = row.as_str();
                    while !rest.is_empty() {
                        self.check_script_line_allowed(rest, within)?;
                        rest = rest
                            .split_once(char::is_whitespace)
                            .map_or("", |(_, rest)| rest.trim_start());
                    }
                }
            }
        }
        Ok(())
    }

    pub(in crate::app) fn run_script_command_line(
        &mut self,
        cmd: &str,
        finish: bool,
        chain: bool,
    ) -> Task<Message> {
        self.script_command_rejected = None;
        self.run_command_line_impl(cmd, finish, chain, true)
    }

    /// `INSERT B1 40,20 …` as `-INSERT B1 40,20 …`; `BLOCK` and `TABLE 3 4 …`
    /// the same. `TABLE INSERTROW 2` stays: it edits the selected table.
    /// `BCLOSE S` / `BCLOSE D` answer the save question on the line.
    fn command_line_form(&self, line: &str) -> Option<String> {
        let (typed, rest) = line.trim_start().split_once(char::is_whitespace)?;
        let first = rest.split_whitespace().next()?;
        let verb = self
            .resolve_alias(typed)
            .unwrap_or_else(|| typed.to_string())
            .to_ascii_uppercase();
        let dashed = match verb.trim_start_matches(['_', '.']) {
            // The default LA opens LAYERS. With options, LA NEW Walls
            // must reach LAYER as one line before NEW can start a drawing.
            "LAYERS" if typed.eq_ignore_ascii_case("LA") => "LAYER",
            "INSERT" => "-INSERT",
            "BLOCK" | "BMAKE" => "-BLOCK",
            "TABLE" if first.parse::<u32>().is_ok() => "-TABLE",
            "BCLOSE" if self.tabs[self.active_tab].active_block_edit.is_some() => {
                let word = first.trim_start_matches('_').to_ascii_uppercase();
                let close = match word.as_str() {
                    "" => return None,
                    word if "SAVE".starts_with(word) => "BEDIT_SAVE",
                    word if "DISCARD".starts_with(word) => "BEDIT_DISCARD",
                    _ => return None,
                };
                let rest = rest.trim_start()[first.len()..].trim_start();
                return Some(format!("{close} {rest}").trim_end().to_string());
            }
            _ => return None,
        };
        Some(format!("{dashed} {rest}"))
    }

    /// `chain`: words a command that took none leaves behind start the next
    /// command, as a script line (`REGEN CIRCLE 0,0 5`) expects. Off, they stay
    /// unconsumed.
    pub(in crate::app) fn run_command_line_impl(
        &mut self,
        cmd: &str,
        finish: bool,
        chain: bool,
        script_restricted: bool,
    ) -> Task<Message> {
        // A word alone is a command typed or clicked, unless a script sent it.
        let fed = u32::from(!finish || script_restricted || quoted_words(cmd).len() > 1);
        self.fed_lines += fed;
        let task = self.recorded(
            |_| Some(cmd.trim().to_string()),
            |app| app.run_command_line_words(cmd, finish, chain, script_restricted),
        );
        self.fed_lines -= fed;
        task
    }

    fn run_command_line_words(
        &mut self,
        cmd: &str,
        finish: bool,
        chain: bool,
        script_restricted: bool,
    ) -> Task<Message> {
        // A script or a user command row starts a command as typed; the
        // command line uppercases the verb on Enter, so do the same here.
        // An answer to a running command keeps its case.
        let upper;
        let starts = self.tabs[self.active_tab].active_cmd.is_none() && self.text_inline.is_none();
        let cmd = match upper_verb(cmd).filter(|_| starts) {
            Some(line) => {
                upper = line;
                upper.as_str()
            }
            None => cmd,
        };
        if script_restricted && self.refuse_script_command(cmd) {
            return Task::none();
        }
        let trimmed = cmd.trim_start();
        if trimmed
            .split_whitespace()
            .next()
            .is_some_and(|verb| verb.eq_ignore_ascii_case("TABLEDIT"))
        {
            return self.run_command_line_impl(
                &format!("-TABLEDIT{}", &trimmed[8..]),
                finish,
                chain,
                script_restricted,
            );
        }
        // The bare verb opens a palette or window, which takes no words: with
        // values on the line the command line form answers them.
        if starts {
            if let Some(line) = self.command_line_form(cmd) {
                return self.run_command_line_impl(&line, finish, chain, script_restricted);
            }
        }
        // Words after -WBLOCK answer its prompts, the file name first: no file
        // dialog opens.
        if let Some((verb, words)) = trimmed.split_once(char::is_whitespace) {
            if starts
                && matches!(verb.to_ascii_uppercase().as_str(), "-WBLOCK" | "-WB")
                && !words.trim().is_empty()
            {
                // A script was let through above, and may not name a step.
                return self.run_command_line_impl(
                    &format!("_-WBLOCKFILE {words}"),
                    finish,
                    chain,
                    false,
                );
            }
        }
        // A plugin command runs beside the window: nothing new until it ends.
        if self.plugin_run_refuses(cmd) {
            return Task::none();
        }
        let i = self.active_tab;
        self.command_line.unconsumed.clear();
        let tokens = quoted_words(cmd);
        if tokens.len() <= 1 {
            return self.dispatch_command(cmd);
        }
        if let Some(task) = self.run_plugin_line(i, cmd, finish, chain, script_restricted) {
            return task;
        }
        if takes_whole_line(&tokens) {
            return self.dispatch_command(cmd);
        }
        // `ORTHO ON`, `SNAP 5`: the verb alone would switch the aid over. The
        // rest of the line goes on to the next command.
        // `SETVAR LTSCALE 2` the same, with the name before the value.
        let inline = match setvar_words(&tokens) {
            Some(value) => Some((format!("SETVAR {} {value}", tokens[1]), 3)),
            None => drafting_aid_with_value(&tokens)
                .then(|| (format!("{} {}", tokens[0], tokens[1]), 2)),
        };
        if let Some((line, taken)) = inline {
            let set = self.dispatch_command(&line);
            return self.go_on_with_rest(set, &tokens[taken..], finish, chain, script_restricted);
        }
        // Close an earlier step first so only what the probe opens is dropped below.
        self.finish_pending_history(i);
        let pending_before = self.pending.pending_setvar.clone();
        let Some(start_task) =
            self.try_dispatch_command(tokens[0], crate::app::commands::CommandSource::Program)
        else {
            // The first word is no command; the whole line may still be one.
            return self.dispatch_command(cmd);
        };
        self.clear_idle_tool_highlight();
        if self.tabs[i].active_cmd.is_none() {
            // A variable the bare word asked a value for: the next word is
            // that answer, as Enter would send it; the rest goes on.
            if self.pending.pending_setvar.is_some() && self.pending.pending_setvar != pending_before {
                let Some(answer) = self.answer_started_setvar(i, &tokens, script_restricted) else {
                    return start_task;
                };
                let done = Task::batch([start_task, answer]);
                return self.go_on_with_rest(done, &tokens[2..], finish, chain, script_restricted);
            }
            // Not an interactive tool — an inline-argument command (`PDMODE 3`).
            // The bare word only probed it: a step it kept without changing
            // anything is not an undo step of its own.
            self.drop_unchanged_pending_history(i);
            if let Some(task) =
                self.try_dispatch_command(cmd, crate::app::commands::CommandSource::Program)
            {
                self.clear_idle_tool_highlight();
                return task;
            }
            // The command takes no words after it and has run: the rest of
            // the line goes on to the next command, as Enter would send it.
            return self.go_on_with_rest(start_task, &tokens[1..], finish, chain, script_restricted);
        }
        let toks: Vec<String> = tokens.iter().map(|s| s.to_string()).collect();
        let finish_task = self.finish_active_command(&toks, finish);
        Task::batch([start_task, finish_task])
    }

    /// Whether a script may not run `cmd`: the reason is reported and kept for
    /// the script.
    fn refuse_script_command(&mut self, cmd: &str) -> bool {
        if !self.prefs.script_commands {
            let err = "running commands from a script is turned off (SCRIPTCOMMANDS = 0); turn it on at the command line with SCRIPTCOMMANDS 1".to_owned();
            self.script_command_rejected = Some(err.clone());
            self.command_line.push_error(&err);
            return true;
        }
        if let Err(err) = self.check_script_command_allowed(cmd) {
            self.script_command_rejected = Some(err.clone());
            self.command_line.push_error(&err);
            return true;
        }
        false
    }

    /// Give the whole line to the plugins; `None` when none of them takes it.
    fn run_plugin_line(
        &mut self,
        i: usize,
        cmd: &str,
        finish: bool,
        chain: bool,
        script_restricted: bool,
    ) -> Option<Task<Message>> {
        // Plugin commands parse their own inline arguments from the whole line
        // (e.g. `HC_PIPE 2B 2C 1.25 0.013`), so offer the full command to plugin
        // dispatch first. A built-in interactive tool matches only its bare name
        // (`LINE`), so the full line is not a plugin command and falls through to
        // the caller, which feeds its words one by one. (#162)
        // The window draws once before a plugin command starts (#3650).
        let frame_drawn = self.plugins.plugin_frame_drawn;
        if !self.plugin_ui.suppress_plugin_dispatch {
            if let Some(task) =
                self.defer_plugin_line(cmd, || crate::app::plugin_frame::Resume::Line {
                    line: cmd.to_string(),
                    finish,
                    chain,
                    script_restricted,
                })
            {
                return Some(task);
            }
            if let Some(task) = self.begin_plugin_run(i, cmd, frame_drawn) {
                self.tabs[i].remember_command(cmd);
                self.command_line.record_recent(cmd);
                return Some(task);
            }
        }
        if !self.plugin_ui.suppress_plugin_dispatch && crate::plugin::try_dispatch(self, i, cmd) {
            self.tabs[i].remember_command(cmd);
            self.command_line.record_recent(cmd);
            // The plugin read the whole line, so its words were that command's
            // arguments. A prompt the command opened is waiting for the user:
            // feeding it those words and the line's Enter would answer or
            // cancel it before it is shown.
            let plugin_prompt_open = self.tabs[i]
                .active_cmd
                .as_ref()
                .is_some_and(|command| command.name() == "PLUGIN");
            if cmd.trim().starts_with('(') || plugin_prompt_open {
                return Some(self.finish_dispatch(cmd));
            }
            let toks: Vec<String> = quoted_words(cmd).iter().map(|s| s.to_string()).collect();
            return Some(self.finish_active_command(&toks, finish));
        }
        // A line no plugin took goes the built-in way as it came.
        self.plugins.plugin_frame_drawn = frame_drawn;
        None
    }

    /// Go on with the words a finished command left on the line: run them, or
    /// without `chain` keep them for the caller.
    fn go_on_with_rest(
        &mut self,
        done: Task<Message>,
        rest: &[&str],
        finish: bool,
        chain: bool,
        script_restricted: bool,
    ) -> Task<Message> {
        if rest.is_empty() {
            return done;
        }
        if !chain {
            self.command_line.unconsumed = rest.iter().map(|s| s.to_string()).collect();
            return done;
        }
        let rest = rest.join(" ");
        Task::batch([
            done,
            self.run_command_line_impl(&rest, finish, chain, script_restricted),
        ])
    }

    /// Answer the variable the first word asked a value for with the second
    /// word. `None` when a script may not set it.
    fn answer_started_setvar(
        &mut self,
        i: usize,
        tokens: &[&str],
        script_restricted: bool,
    ) -> Option<Task<Message>> {
        self.drop_unchanged_pending_history(i);
        let name = self.pending.pending_setvar.take().unwrap_or_default();
        if script_restricted && name.eq_ignore_ascii_case("SCRIPTCOMMANDS") {
            let err =
                "the command SETVAR SCRIPTCOMMANDS cannot be run from a script".to_owned();
            self.script_command_rejected = Some(err.clone());
            self.command_line.push_error(&err);
            return None;
        }
        self.command_line.restate_last_command(tokens[0]);
        self.command_line.answer_last_prompt(tokens[1]);
        Some(self.dispatch_command(&format!("SETVAR {name} {}", tokens[1])))
    }

    /// Feed `tokens[1..]` to the active interactive command as points / option
    /// keywords, then terminate it as if Enter were pressed. No-op when no
    /// command is active.
    ///
    /// Two things happen when the tokens run out mid-way, both needed so a
    /// headless caller can tell what actually happened:
    ///
    /// * If the in-place text editor took over (the `TEXT` content step — the
    ///   command itself has already ended by then, `active_cmd` is `None`), the
    ///   remaining tokens are that text: they are typed into the editor and
    ///   committed, the same messages the control surface's `text_input` /
    ///   `text_commit` actions dispatch. Without this the tail of the line was
    ///   silently dropped and `TEXT 0,0 5 0 hi` created nothing at all.
    /// * Anything still left over was never claimed by any prompt; it is
    ///   recorded in [`CommandLine::unconsumed`] instead of vanishing.
    pub(in crate::app) fn finish_active_command(
        &mut self,
        tokens: &[String],
        finish: bool,
    ) -> Task<Message> {
        let i = self.active_tab;
        if self.tabs[i].active_cmd.is_none() {
            return Task::none();
        }
        self.point_input.last_point = None;
        // An editor that is *already* open belongs to someone else (an earlier
        // line that stopped at the content step). Only the editor this line
        // opens by feeding its own tokens may be handed the tail.
        let editor_was_open = self.text_inline.is_some();
        let mtext_was_open = self.mtext_editor.is_some();
        let mut tasks = Vec::new();
        // First token is the command verb itself; prompts start consuming after it.
        let mut consumed = 1;
        let mut paused = false;
        for (idx, tok) in tokens[1..].iter().enumerate() {
            if self.tabs[i].active_cmd.is_none() {
                break;
            }
            let trimmed = tok.trim();
            if trimmed.eq_ignore_ascii_case("PAUSE") || trimmed == "\\" {
                let mut remainder: Vec<String> = tokens[1 + idx + 1..].to_vec();
                // The line still ends with an Enter; it waits behind the pause
                // instead of being dropped with it.
                if finish {
                    remainder.push("ENTER".to_string());
                }
                self.tabs[i].pending_pause_tokens = Some(remainder);
                consumed = tokens.len();
                paused = true;
                break;
            }
            let before = self.typed_step_state(i);
            tasks.push(self.feed_active_cmd(unquote(tok)));
            consumed += 1;
            // A refused value stops the line: the next word is no answer to
            // this prompt, and Enter would take its default instead. A point
            // more than the command asks for is no value and stops nothing.
            if finish
                && crate::app::helpers::parse_coord(unquote(tok)).is_none()
                && before.is_some_and(|before| self.typed_step_refused(i, before))
            {
                self.command_line.unconsumed = tokens[consumed..].to_vec();
                // Inside an option the first Escape only leaves the option.
                for _ in 0..4 {
                    if self.tabs[i].active_cmd.is_none() {
                        break;
                    }
                    tasks.push(self.feed_command(StepInput::Escape));
                }
                return Task::batch(tasks);
            }
            // A command that waits for a read takes the rest of the line
            // when the read ends, as after a PAUSE.
            if self.tabs[i]
                .active_cmd
                .as_ref()
                .is_some_and(|command| command.import_read().is_some_and(|c| c.waits_for_read()))
            {
                let mut remainder: Vec<String> = tokens[1 + idx + 1..].to_vec();
                if finish {
                    remainder.push("ENTER".to_string());
                }
                self.tabs[i].pending_pause_tokens = Some(remainder);
                consumed = tokens.len();
                paused = true;
                break;
            }
        }
        if !editor_was_open && self.text_inline.is_some() && consumed < tokens.len() {
            // Fill the editor the same way `|v0| Message::TextInline(TextInlineMsg::Input(v0))` does, then
            // commit *synchronously* so the outcome is observable: dispatching
            // `TextInlineOk` as a task would hide whether the entity was really
            // created, and the tail token would be counted as consumed either
            // way — the caller would have no way to tell "text created" from
            // "text silently dropped".
            if let Some(editor) = self.text_inline.as_mut() {
                editor.value = tokens[consumed..].join(" ");
            }
            let committed = self.text_inline_commit();
            tasks.push(self.post_editor_closed(committed));
            if committed {
                consumed = tokens.len();
                // `TEXT` repeats by design: on a committed string it re-arms for
                // the next line (`open_next_line`), which re-opens the editor. A
                // batch line is a complete unit, and leaving that repeat armed
                // would make the *next* line get eaten as the next text position,
                // so end the command here, exactly as Esc does in the GUI.
                self.scripts.escape_keeps_rows = self.scripts.script_running;
                tasks.push(Task::done(Message::CommandLine(CommandLineMsg::Escape)));
            }
            // On a failed commit the tokens stay unconsumed (assigned below), so
            // the caller still sees the text it passed in.
        }
        // The same for a note typed after the points of MLEADER or MTEXT: it is
        // the text of the editor this line opened. A last empty word ends it.
        let note = tokens[consumed.min(tokens.len())..]
            .iter()
            .map(|word| unquote(word))
            .collect::<Vec<_>>()
            .join(" ");
        if !mtext_was_open && !note.trim().is_empty() {
            if let Some(editor) = self.mtext_editor.as_mut() {
                editor.content =
                    iced::widget::text_editor::Content::with_text(note.trim_end());
                let committed = self.mtext_commit();
                if self.mtext_editor.is_none() {
                    tasks.push(self.post_editor_closed(committed));
                    consumed = tokens.len();
                }
            }
        }
        if consumed < tokens.len() {
            self.command_line.unconsumed = tokens[consumed..].to_vec();
        }
        if !paused && finish {
            tasks.push(self.feed_command(StepInput::Enter));
            tasks.push(self.finish_line_attributes(i));
        }
        Task::batch(tasks)
    }

    /// A line that runs an insert to its end answers the block's attributes
    /// too: the ones it gives no value for keep their default. The attribute
    /// form that opened over the insert has nothing left to ask.
    fn finish_line_attributes(&mut self, i: usize) -> Task<Message> {
        let rows = |app: &Self| {
            app.attribute_dialogs
                .insert_attr_dialog
                .as_ref()
                .filter(|dialog| dialog.edit.is_none())
                .map(|dialog| dialog.rows.len())
        };
        let Some(count) = rows(self) else {
            return Task::none();
        };
        let mut tasks = Vec::new();
        for _ in 0..count {
            if self.tabs[i].active_cmd.is_none() {
                break;
            }
            tasks.push(self.feed_command(StepInput::Enter));
        }
        if self.tabs[i].active_cmd.is_none() && rows(self).is_some() {
            self.attribute_dialogs.insert_attr_dialog = None;
            self.close_active_modal();
        }
        Task::batch(tasks)
    }

    /// What a typed value is checked against by [`Self::typed_step_refused`]:
    /// the errors printed so far and what the step shows. `None` while objects
    /// are selected, where a word that finds nothing does not end the step.
    fn typed_step_state(&self, i: usize) -> Option<(u64, (String, Vec<String>))> {
        let command = self.tabs[i].active_cmd.as_deref()?;
        let selecting = command.needs_entity_pick()
            || command.selection_gathering().is_some_and(|cap| cap.is_selection_gathering());
        (!selecting)
            .then(|| (self.command_line.error_revision, crate::command::step_signature(command)))
    }

    /// True when the value just typed was refused: an error was printed and
    /// the command still asks the same question.
    fn typed_step_refused(&self, i: usize, before: (u64, (String, Vec<String>))) -> bool {
        self.command_line.error_revision != before.0
            && self.typed_step_state(i).is_some_and(|now| now.1 == before.1)
    }

    /// Feed one line from a command script (.scr) into the command pipeline.
    ///
    /// If an interactive command is active, the line (or its tokens) is routed to
    /// the active command's prompts (e.g. coordinates or options). If no command
    /// is active, the line starts a new command (supporting both bare verbs and
    /// inline single-line commands).
    pub(in crate::app) fn feed_script_line(&mut self, line: &str) -> Task<Message> {
        let i = self.active_tab;
        let trimmed = line.trim();

        // 1. Text editor currently open (e.g. TEXT command content step).
        if self.text_inline.is_some() {
            if let Some(editor) = self.text_inline.as_mut() {
                editor.value = line.to_string();
            }
            let committed = self.text_inline_commit();
            let task = self.post_editor_closed(committed);
            return if committed {
                self.scripts.escape_keeps_rows = self.scripts.script_running;
                Task::batch([task, Task::done(Message::CommandLine(CommandLineMsg::Escape))])
            } else {
                task
            };
        }

        // The multiline editor an earlier row opened for a new note (MTEXT,
        // MLEADER): each row is a line of it, a blank one ends it.
        if self
            .mtext_editor
            .as_ref()
            .is_some_and(|editor| editor.editing.is_none() || editor.joins_run.is_some())
        {
            if trimmed.is_empty() {
                return self.end_script_note();
            }
            let started = std::mem::replace(&mut self.scripts.note_rows, true);
            if let Some(editor) = self.mtext_editor.as_mut() {
                let text = match started {
                    true => format!("{}\\P{line}", editor.content.text().trim_end_matches('\n')),
                    false => line.to_string(),
                };
                editor.content = iced::widget::text_editor::Content::with_text(&text);
            }
            return Task::none();
        }

        // 2. Blank line submits Enter to the active command (or repeats last).
        if trimmed.is_empty() {
            if self.tabs[i].active_cmd.is_some() {
                return self.feed_command(StepInput::Enter);
            }
            // Same repeat the command line's empty Enter gives.
            if let Some(cmd) = self.tabs[i].last_cmd.clone() {
                return self.dispatch_command(&cmd);
            }
            return Task::none();
        }

        // A bare LINETYPE keeps its prompts in a script, as a window has no
        // answers to read from the following lines.
        if self.tabs[i].active_cmd.is_none()
            && (self.scripts.user_runs.is_empty() || self.script_answers())
            && (trimmed.eq_ignore_ascii_case("LINETYPE") || trimmed.eq_ignore_ascii_case("LT"))
        {
            return self.dispatch_command("LINETYPE PROMPT");
        }

        // 3. A command is currently active: route to its prompt handlers.
        if self.tabs[i].active_cmd.is_some() {
            if self.tabs[i]
                .active_cmd
                .as_ref()
                .map(|c| c.input_kind().is_free_text())
                .unwrap_or(false)
            {
                return self.feed_command(StepInput::Text(trimmed.to_string()));
            }

            let tokens: Vec<&str> = trimmed.split_whitespace().collect();
            let mut tasks = Vec::new();
            for tok in tokens {
                if self.tabs[i].active_cmd.is_none() {
                    // Preceding token finished the active command; remaining tokens start a new one.
                    tasks.push(self.run_command_line(tok));
                } else {
                    tasks.push(self.feed_active_cmd(tok));
                }
            }
            return Task::batch(tasks);
        }

        // 4. No command is active: run as top-level command.
        self.run_command_line(trimmed)
    }

    /// Close the text editor script rows wrote a note into, keeping the note.
    pub(in crate::app) fn end_script_note(&mut self) -> Task<Message> {
        self.scripts.note_rows = false;
        if self.mtext_editor.is_none() {
            return Task::none();
        }
        let committed = self.mtext_commit();
        if self.mtext_editor.is_some() {
            return Task::none();
        }
        self.post_editor_closed(committed)
    }
}

/// Whether the line starts with a drafting aid and the state or the spacing to
/// give it. Any other word after the verb is a command of its own.
fn drafting_aid_with_value<S: AsRef<str>>(tokens: &[S]) -> bool {
    let (Some(verb), Some(value)) = (tokens.first(), tokens.get(1)) else {
        return false;
    };
    let verb = verb.as_ref().to_ascii_uppercase();
    let value = value.as_ref();
    matches!(verb.as_str(), "ORTHO" | "POLAR" | "SNAP" | "GRID")
        && (value.eq_ignore_ascii_case("ON")
            || value.eq_ignore_ascii_case("OFF")
            || value.starts_with(|c: char| c.is_ascii_digit() || "+-.=".contains(c)))
}

/// The value of a `SETVAR <name> <value>` line whose value ends for certain, a
/// number or a quoted text: the words after it are the next command. Any other
/// value takes the whole line, since a name may hold spaces.
fn setvar_words<'a>(tokens: &[&'a str]) -> Option<&'a str> {
    let [verb, _, value, ..] = tokens else { return None };
    (verb.eq_ignore_ascii_case("SETVAR")
        && (value.starts_with('"') || value.parse::<f64>().is_ok()))
    .then(|| unquote(value))
}

/// Whether the words after 3DROTATE are its one-line form, an optional axis
/// letter and an angle. Anything else answers the interactive prompts.
fn rotate3d_line_form(words: &[&str]) -> bool {
    let axis = |word: &str| matches!(word.to_ascii_uppercase().as_str(), "X" | "Y" | "Z");
    let angle = |word: &str| crate::entities::common::parse_angle(word).is_some();
    match words {
        [only] => !axis(only) && angle(only),
        [first, second] => axis(first) && angle(second),
        _ => false,
    }
}

/// Whether the words after SLICE are its world-plane form: an optional
/// X / Y / Z and a plain number (`Z 10`, `X -3.5 TOP`, `10`). A point such
/// as `10,0,0` is not a number, so the interactive options keep it.
fn slice_line_form(args: &[&str]) -> bool {
    let number = |word: Option<&&str>| word.is_some_and(|word| word.parse::<f64>().is_ok());
    match args.first() {
        Some(axis) if ["X", "Y", "Z"].iter().any(|a| axis.eq_ignore_ascii_case(a)) => {
            number(args.get(1))
        }
        first => number(first),
    }
}

/// Whether the words after -DIMSTYLE write a variable of a style:
/// `VARIABLES ISO-25 DIMTXT 3.0`.
fn dimstyle_write_form(args: &[&str]) -> bool {
    args.len() >= 4
        && ["V", "VARIABLES"]
            .iter()
            .any(|option| args[0].eq_ignore_ascii_case(option))
}

/// `line` with its first word in uppercase, as the command line sends it, or
/// `None` when nothing changes. Arguments keep their case (names, paths,
/// text), and a LISP expression or variable is left alone.
fn upper_verb(line: &str) -> Option<String> {
    let line = line.trim_start();
    if line.starts_with(['(', '!']) {
        return None;
    }
    let (verb, rest) = match line.split_once(char::is_whitespace) {
        Some((verb, _)) => (verb, &line[verb.len()..]),
        None => (line, ""),
    };
    if !verb.chars().any(char::is_lowercase) {
        return None;
    }
    Some(format!("{}{rest}", verb.to_uppercase()))
}

#[cfg(test)]
mod upper_verb_tests {
    use super::upper_verb;

    #[test]
    fn only_the_first_word_is_uppercased() {
        assert_eq!(upper_verb("-layer New Ab").as_deref(), Some("-LAYER New Ab"));
        assert_eq!(upper_verb("zoom").as_deref(), Some("ZOOM"));
        assert_eq!(upper_verb("ZOOM e"), None);
        assert_eq!(upper_verb("(setq a 1)"), None);
        assert_eq!(upper_verb("!a"), None);
    }
}
