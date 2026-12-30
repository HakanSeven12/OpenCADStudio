//! OpenCADStudio-style command line — bottom panel with input and history

mod idle_caret;

use iced::time::Instant;

use crate::ui::message::Message;
use crate::command::CmdOption;
use crate::t;
use iced::widget::{
    button, column, container, opaque, row, rule, scrollable, stack, text, text_editor, text_input,
    Space,
};
use iced::{Background, Border, Color, Element, Length, Padding, Theme};
use std::ops::Range;

use crate::ui::style::common::accessible_accent_threshold;
use crate::ui::style::{kit_metrics as km, text as ui_text};
pub use crate::command::prompt::{value_prompt, value_prompt_bare, value_prompt_or_none};
use crate::ui::messages::ControlMsg;

/// Maximum entries kept for the context menu's "Recent Input" list.
pub const RECENT_INPUT_CAP: usize = 10;

pub const CMD_INPUT_ID: &str = "cmd_input";
pub const HISTORY_SCROLL_ID: &str = "command_history_scroll";

/// How long a history entry stays visible on the overlay before fading
/// out. Picking the full archive happens through the dropdown button.
/// Default for `COMMANDLINEFADETIME` (ms); the live value lives on
/// [`CommandLine::fade_ms`] so it can be changed via SETVAR.
pub const DEFAULT_COMMANDLINE_FADE_MS: u32 = 3000;
/// COMMANDLINEFADETIME bounds in milliseconds: 0 means never fade,
/// 60000 keeps lines for a full minute.
pub const COMMANDLINE_FADE_MIN_MS: u32 = 0;
pub const COMMANDLINE_FADE_MAX_MS: u32 = 60000;

/// Resizable full-history editor bounds. The live upper bound also follows the
/// window height so the command input and a useful drawing area remain visible.
pub const HISTORY_HEIGHT_MIN: f32 = 72.0;
pub const HISTORY_HEIGHT_DEFAULT: f32 = 180.0;
pub const HISTORY_HEIGHT_MAX: f32 = 560.0;

/// Width of the command line in logical pixels, set by dragging its right
/// edge (#4482). The drawing area's width still caps it.
pub const WIDTH_MIN: f32 = 360.0;
pub const WIDTH_DEFAULT: f32 = 720.0;
pub const WIDTH_MAX: f32 = 4000.0;

pub fn history_max_height(window_height: f32) -> f32 {
    if window_height.is_finite() {
        (window_height * 0.60).clamp(HISTORY_HEIGHT_MIN, HISTORY_HEIGHT_MAX)
    } else {
        HISTORY_HEIGHT_DEFAULT
    }
}

/// How many autocomplete matches the suggestion popup shows at once.
const AUTOCOMPLETE_LIMIT: usize = 8;
/// How many drawing names the suggestion popup shows under the commands.
const CONTENT_LIMIT: usize = 4;

/// The badge a command a LISP routine defined wears in the suggestions, the
/// λ of the LISP plugin, so it stands out from the built-in commands.
const LISP_COMMAND_ICON: &[u8] = include_bytes!("../../../../assets/icons/lisp_command.svg");
/// The line beside a LISP command in the suggestions.
const LISP_COMMAND_SUMMARY: &str = "A command defined by a loaded LISP routine.";

/// The kind of a drawing name that the command line suggests while no
/// command runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ContentKind {
    Layer,
    Block,
    HatchPattern,
    View,
    TextStyle,
    DimStyle,
    VisualStyle,
}

impl ContentKind {
    /// The command whose icon the suggestion row shows.
    fn icon_command(self) -> &'static str {
        match self {
            Self::Layer => "LAYER",
            Self::Block => "INSERT",
            Self::HatchPattern => "HATCH",
            Self::View => "VIEW",
            Self::TextStyle => "STYLE",
            Self::DimStyle => "DIMSTYLE",
            Self::VisualStyle => "VISUALSTYLES",
        }
    }

    fn label(self) -> std::borrow::Cow<'static, str> {
        match self {
            Self::Layer => t!("Layer"),
            Self::Block => t!("Block"),
            Self::HatchPattern => t!("Hatch"),
            Self::View => t!("View"),
            Self::TextStyle => t!("Text Style"),
            Self::DimStyle => t!("Dimension Style"),
            Self::VisualStyle => t!("Visual Style"),
        }
    }
}

/// One row of the list at the cursor: its icon and text, and what a click on
/// it sends, the same message as that row of the command line's list.
#[derive(Debug, Clone)]
pub struct CursorRow {
    pub icon: Option<&'static [u8]>,
    pub label: String,
    pub pick: CommandLineMsg,
    /// What the command or system variable does, shown beside the list for
    /// the highlighted or hovered row (with command descriptions on).
    pub summary: Option<std::borrow::Cow<'static, str>>,
}

/// A drawing name that contains the text typed at the command line.
#[derive(Clone, Debug)]
pub struct ContentMatch {
    pub kind: ContentKind,
    pub name: String,
    /// A layer's colour, for the swatch.
    pub color: Option<document::types::Color>,
}

/// Collapsible autocomplete category shown under matching commands (#4695).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SuggestionGroup {
    SystemVariable,
    Layer,
    Block,
    HatchPattern,
    View,
    TextStyle,
    DimStyle,
    VisualStyle,
}

impl SuggestionGroup {
    pub const ALL: [Self; 8] = [
        Self::SystemVariable,
        Self::Layer,
        Self::Block,
        Self::HatchPattern,
        Self::View,
        Self::TextStyle,
        Self::DimStyle,
        Self::VisualStyle,
    ];

    /// The group's bit among the kinds left out of the list; the commands
    /// have [`COMMANDS_BIT`].
    pub fn bit(self) -> u16 {
        COMMANDS_BIT << (self as u16 + 1)
    }

    fn from_content_kind(kind: ContentKind) -> Self {
        match kind {
            ContentKind::Layer => Self::Layer,
            ContentKind::Block => Self::Block,
            ContentKind::HatchPattern => Self::HatchPattern,
            ContentKind::View => Self::View,
            ContentKind::TextStyle => Self::TextStyle,
            ContentKind::DimStyle => Self::DimStyle,
            ContentKind::VisualStyle => Self::VisualStyle,
        }
    }

    fn icon_command(self) -> &'static str {
        match self {
            Self::SystemVariable => "SETVAR",
            Self::Layer => ContentKind::Layer.icon_command(),
            Self::Block => ContentKind::Block.icon_command(),
            Self::HatchPattern => ContentKind::HatchPattern.icon_command(),
            Self::View => ContentKind::View.icon_command(),
            Self::TextStyle => ContentKind::TextStyle.icon_command(),
            Self::DimStyle => ContentKind::DimStyle.icon_command(),
            Self::VisualStyle => ContentKind::VisualStyle.icon_command(),
        }
    }

    pub fn label(self) -> std::borrow::Cow<'static, str> {
        match self {
            Self::SystemVariable => t!("System Variables"),
            Self::Layer => t!("Layers"),
            Self::Block => t!("Blocks"),
            Self::HatchPattern => t!("Hatch Patterns"),
            Self::View => t!("Named Views"),
            Self::TextStyle => t!("Text Styles"),
            Self::DimStyle => t!("Dimension Styles"),
            Self::VisualStyle => t!("Visual Styles"),
        }
    }
}

/// The commands' bit among the kinds left out of the suggestion list.
pub const COMMANDS_BIT: u16 = 1;

#[derive(Clone, Debug)]
enum PopupRow {
    Command {
        name: String,
        contextual_index: Option<usize>,
    },
    GroupHeader {
        group: SuggestionGroup,
        count: usize,
        expanded: bool,
    },
    SystemVariable(String),
    Content(ContentMatch),
}

// ── The bar's sizes ────────────────────────────────────────────────────────
/// A history line's padding, and a suggestion row's.
const LINE_PAD: [f32; 2] = [km::LINE, km::GRID_INSET_L];
const ROW_PAD: [f32; 2] = [2.0 * km::LINE, km::GRID_INSET_L];
/// An option pill's padding, and a small button's.
const PILL_PAD: [f32; 2] = [km::LINE, crate::ui::style::kit_metrics::DROPDOWN_ITEM_PAD_X];
const BUTTON_PAD: [f32; 2] = [
    2.0 * km::LINE,
    crate::ui::style::kit_metrics::DROPDOWN_ITEM_PAD_X,
];
/// Around the autocomplete list.
const LIST_PAD: [f32; 2] = [km::TOOL_GAP, km::GRID_INSET_L];
/// Between a row's parts, and between the bar's buttons.
const ITEM_GAP: f32 = km::TAB_INNER_GAP;
const BUTTON_GAP: f32 = 2.0 * km::LINE;
/// A colour swatch in a suggestion row, and the slot its icon takes.
const SWATCH: f32 = 12.0;
const ICON_SLOT: f32 = km::CHECK;
/// The input row: the drawing tab bar's and status bar's height.
pub const BAR_H: f32 = 30.0;

fn cmd_input_id() -> iced::widget::Id {
    iced::widget::Id::new(CMD_INPUT_ID)
}

/// Footer pill state for the automation channel. `waiting` — a client
/// `user_select` / `getpoint` is parked and the person at the screen must
/// answer — outranks `busy`: the screen has to say "act now", not just
/// "something is running".
fn mcp_status(enabled: bool, busy: bool, waiting: bool) -> (&'static str, fn(&Theme) -> Color) {
    if !enabled {
        ("MCP control is off", crate::ui::style::chrome::danger)
    } else if waiting {
        (
            "MCP is waiting for you to pick — Enter confirms, Esc cancels",
            crate::ui::style::chrome::accent,
        )
    } else if busy {
        ("MCP is handling a request", |theme: &Theme| {
            theme.palette().warning.base.color
        })
    } else {
        ("MCP control is ready", crate::ui::style::chrome::success)
    }
}

/// Drop a prompt's "[A / B / …]" option listing — used for the pinned line
/// and the prompt at the crosshairs
/// when the same options render as clickable buttons beside it. Only a
/// bracket group that reads as a listing goes (several choices, or a single
/// choice that is one of `options`); an informational group such as
/// "[3 objects]" or "[base 1.0,2.0]" stays. Collapses the leftover double
/// spaces and the orphaned " :" the removal leaves behind.
pub fn strip_option_listing(s: &str, options: &[CmdOption]) -> String {
    let Some(a) = s.find('[') else {
        return s.to_string();
    };
    let Some(off) = s[a..].find(']') else {
        return s.to_string();
    };
    let inner = s[a + 1..a + off].trim();
    let is_listing = inner.contains('/')
        || inner.contains('|')
        || inner.contains('=')
        || options
            .iter()
            .any(|o| o.label.eq_ignore_ascii_case(inner) || o.keyword.eq_ignore_ascii_case(inner));
    if !is_listing {
        return s.to_string();
    }
    let mut out = format!("{}{}", &s[..a], &s[a + off + 1..]);
    while out.contains("  ") {
        out = out.replace("  ", " ");
    }
    out.replace(" :", ":").trim().to_string()
}

/// Whether pasted command-line text holds SVG markup, which the copy commands
/// put on the system clipboard beside their own copy.
fn is_svg_markup(text: &str) -> bool {
    text.contains("<svg")
}

/// An option label split around the letters typed to pick it: the capitals
/// (`T` in `Ttr`, `RE` in `REpeat`, `X` in `eXit`), or the whole label when
/// it has no lower case (`3P`).
fn option_shortcut(label: &str) -> (&str, &str, &str) {
    if !label.chars().any(char::is_lowercase) {
        return ("", label, "");
    }
    let Some(start) = label.find(|c: char| c.is_uppercase() || c.is_ascii_digit()) else {
        return (label, "", "");
    };
    let len = label[start..]
        .find(|c: char| c.is_lowercase() || c.is_whitespace())
        .unwrap_or(label.len() - start);
    (
        &label[..start],
        &label[start..start + len],
        &label[start + len..],
    )
}

#[cfg(test)]
mod option_shortcut_tests {
    #[test]
    fn the_capitals_are_the_shortcut() {
        use super::option_shortcut as split;
        assert_eq!(split("Ttr"), ("", "T", "tr"));
        assert_eq!(split("REpeat"), ("", "RE", "peat"));
        assert_eq!(split("eXit"), ("e", "X", "it"));
        assert_eq!(split("3P"), ("", "3P", ""));
        assert_eq!(split("2Point"), ("", "2P", "oint"));
        assert_eq!(split("by line"), ("by line", "", ""));
    }
}

// Font swaps must preserve U+276F, U+24D8, and U+2715.
const COMMAND_PREFIX: &str = "❯ ";
const INFO_PREFIX: &str = "ⓘ ";
const ERROR_PREFIX: &str = "✕ ";

fn format_info(msg: &str) -> String {
    if msg.starts_with(INFO_PREFIX) {
        msg.to_string()
    } else {
        format!("{INFO_PREFIX}{msg}")
    }
}

fn format_error(msg: &str) -> String {
    format!("{ERROR_PREFIX}{}: {msg}", t!("Invalid").to_uppercase())
}

const MAX_HISTORY: usize = 64;

/// Opacity of the accent behind selected history text.
const HISTORY_SELECTION_ALPHA: f32 = 0.5;

#[derive(Clone)]
pub struct CommandLine {
    pub input: String,
    /// When the input last changed: the suggestion list waits
    /// INPUTSEARCHDELAY from here.
    pub typed_at: Option<Instant>,
    /// The text input's own value: set to `input` each time the field is
    /// drawn and to each value the field publishes. Keys that arrive in one
    /// event batch are computed by the field on this value, not on `input`;
    /// see `merge_stale_input`. `None` until the field is first drawn.
    pub rendered_input: std::cell::RefCell<Option<String>>,
    /// Depth of active QUIET MACHINE REPLAYS (`CommandRequest::RunQuiet`,
    /// API v13): while > 0, `push` suppresses Command/Output/Info echo so a
    /// plugin's constraint/SETVAR replays leave no machinery noise in the
    /// user-visible history. Errors always surface.
    pub quiet_replay: usize,
    /// Persistent literal-space mode (the `>` toggle button): while on, every
    /// line behaves as if it started with `>` — Space stays in the input
    /// instead of submitting. Saved in the user config.
    pub literal_spaces: bool,
    /// The input holds spaces typed as part of one entry (the "Typed
    /// numbers" choice for a space at a point or number prompt), so the
    /// submit keeps the line whole instead of splitting it into answers.
    /// Taken at each submit.
    pub typed_spaces: bool,
    pub history: Vec<HistoryEntry>,
    pub error_revision: u64,
    pub last_error: Option<String>,
    /// Tokens from the last multi-token command line that no prompt ever
    /// consumed — e.g. a trailing word after an in-place text step, or a typo'd
    /// extra argument (`CIRCLE 0,0 5 9`). The headless automation feeder reports
    /// them so a caller can tell "part of my line was silently dropped" from
    /// "the command ran exactly as typed". Cleared at the start of every
    /// `run_command_line`, not persisted.
    pub unconsumed: Vec<String>,
    /// Successfully dispatched commands used for ↑/↓ recall, newest last.
    /// Stored separately because recall also maintains its own cursor and draft.
    pub cmd_recall: Vec<String>,
    /// Commands actually dispatched, from any source (command line, ribbon,
    /// context menu, shortcuts), newest last. Drives the right-click "Repeat"
    /// menu so it reflects every command source, not only typed ones.
    pub recent_commands: Vec<String>,
    /// Tokens typed into a running command (points, distances, keywords),
    /// newest first, de-duplicated. Drives the context menu's "Recent Input"
    /// submenu so a value can be re-fed with one click. Not persisted.
    pub recent_inputs: Vec<String>,
    /// Current position in `cmd_recall` while navigating (None = not navigating).
    recall_cursor: Option<usize>,
    /// Saved draft input before the user started navigating history.
    recall_draft: String,
    /// When `true`, the dropdown showing the full backlog is open.
    pub history_open: bool,
    /// Persisted height of the full-history editor in logical pixels.
    pub history_height: f32,
    /// Persisted width of the command line in logical pixels.
    pub width: f32,
    /// Enter, node graph and MCP buttons folded away behind the arrow at the
    /// right end of the input row (#4486). Persisted.
    pub tools_hidden: bool,
    /// The field was clicked: it takes the keystrokes from dynamic input
    /// until the command ends (#4539). Clicked between commands, it takes
    /// them for the next one, unless the drawing is clicked first (#5757).
    pub claimed: bool,
    /// A command ran since the click: its end ends the claim.
    pub claim_used: bool,
    /// Offset of the floating command line from its docked spot (bottom
    /// centre of the drawing area), in logical pixels. Zero is docked.
    pub float_offset: iced::Vector,
    /// Index of the currently-highlighted autocomplete suggestion. `None`
    /// means the first match is pre-selected (highlighted) before keyboard
    /// navigation begins. Reset when input changes.
    pub autocomplete_cursor: Option<usize>,
    /// What was typed when a click in the drawing closed the list at the
    /// cursor: the list stays closed until the text changes.
    cursor_list_closed_for: Option<String>,
    /// The text typed before the arrows wrote a highlighted command into
    /// the input: the list stays the one for it while the cursor is set
    /// (#4695).
    autocomplete_needle: String,
    /// Non-command suggestion groups explicitly expanded by the user.
    expanded_groups: rustc_hash::FxHashSet<SuggestionGroup>,
    /// Auto-expanded groups explicitly collapsed during the current query.
    collapsed_this_query: rustc_hash::FxHashSet<SuggestionGroup>,
    /// Suggestions supplied by the active CAD command. When non-empty these
    /// replace normal command-name autocomplete, allowing commands to offer
    /// drawing-specific values such as layers, blocks or styles.
    pub contextual_suggestions: Vec<crate::command::CommandSuggestion>,
    /// Typing lists matching command and drawing names (AUTOCOMPLETEMODE).
    /// Off, only a running command's own suggestions show (#4637).
    suggest_commands: bool,
    /// The kinds the suggestion list leaves out (`SuggestionGroup::bit`).
    hidden_kinds: u16,
    /// Whether the suggestion list shows the commands' descriptions
    /// (CMDDESCRIPTIONS); off, only their names.
    show_descriptions: bool,
    /// Layers, blocks, hatch patterns, named views and styles that contain
    /// `content_input`, shown under the command names while no command runs.
    content_matches: Vec<ContentMatch>,
    /// The typed text that `content_matches` were found for. When the input
    /// changes, the popup does not show them until they are found again.
    content_input: String,
    /// Command names contributed by loaded plugins, refreshed whenever the
    /// enabled-plugin set changes. Merged into autocomplete alongside the
    /// compile-time command registry, so runtime plugin commands are typeable
    /// and discoverable — not only reachable via ribbon buttons (#272).
    pub dynamic_commands: Vec<String>,
    /// The built-in command names that a user can type, from the
    /// application's start registrations. The application sets them: this
    /// crate cannot read the registrations of the application's own commands.
    pub command_names: &'static [&'static str],
    /// Command names a plugin registered while running (a LISP `c:` command
    /// after APPLOAD). Kept apart so a rebuild of [`Self::dynamic_commands`]
    /// from the plugins' manifests folds them back in instead of losing them.
    pub registered_commands: Vec<String>,
    /// Command aliases (uppercase `alias → command`), a copy of the app's alias
    /// table kept here for autocomplete. Aliases are hidden from suggestions
    /// (a terse `CC` never appears) while their target command (`COPYCLIP`)
    /// still does; and when the whole input is an alias, its target is surfaced
    /// as the top suggestion so the highlight matches what Enter runs. (#288)
    pub command_aliases: rustc_hash::FxHashMap<String, String>,
    /// The active command step's prompt, mirrored here so a step change
    /// can be detected and the pinned (non-fading) history line updated.
    step_prompt: Option<String>,
    idle_caret_until: std::cell::Cell<Option<Instant>>,
    /// The active command step's clickable options, mirrored here so they
    /// render as buttons above the input row. Empty when no command is
    /// active or the current step offers no options. (#304)
    step_options: Vec<CmdOption>,
    /// CLIPROMPTLINES: how many temporary prompt lines for a single command
    /// are displayed above the command window (0–50, default 3).
    cliprompt_lines: u8,
    /// COMMANDLINEFADETIME: how long overlay history lines stay visible,
    /// in milliseconds (0–60000, default 3000). 0 means history never fades;
    /// the pinned step prompt still shows.
    fade_ms: u32,
    /// COMMANDLINEOPACITY: how opaque the command line's panels are, in
    /// percent (20–100, default 80), so the drawing shows through.
    opacity_percent: u8,
    /// The family and size the history, prompt and input are written in.
    font_family: String,
    font: iced::Font,
    font_size: f32,
    /// Since when the pointer rests on the overlay history: lines still
    /// showing then stay until it leaves, and fade from that moment.
    hover_since: Option<Instant>,
    /// Lines up to this moment are hidden from the overlay at once (the
    /// right-click menu opened: it must not be fitted above lines that
    /// then fade away).
    collapsed_at: Option<Instant>,
}

impl Default for CommandLine {
    fn default() -> Self {
        Self {
            quiet_replay: 0,
            input: String::new(),
            typed_at: None,
            rendered_input: Default::default(),
            literal_spaces: false,
            typed_spaces: false,
            history: Vec::new(),
            error_revision: 0,
            last_error: None,
            unconsumed: Vec::new(),
            cmd_recall: Vec::new(),
            recent_commands: Vec::new(),
            recent_inputs: Vec::new(),
            recall_cursor: None,
            recall_draft: String::new(),
            history_open: false,
            history_height: 0.0,
            width: WIDTH_DEFAULT,
            tools_hidden: false,
            claimed: false,
            claim_used: false,
            float_offset: iced::Vector::ZERO,
            autocomplete_cursor: None,
            cursor_list_closed_for: None,
            expanded_groups: rustc_hash::FxHashSet::default(),
            collapsed_this_query: rustc_hash::FxHashSet::default(),
            contextual_suggestions: Vec::new(),
            suggest_commands: true,
            hidden_kinds: 0,
            show_descriptions: true,
            content_matches: Vec::new(),
            content_input: String::new(),
            autocomplete_needle: String::new(),
            dynamic_commands: Vec::new(),
            command_names: &[],
            registered_commands: Vec::new(),
            command_aliases: rustc_hash::FxHashMap::default(),
            step_prompt: None,
            idle_caret_until: Default::default(),
            step_options: Vec::new(),
            cliprompt_lines: 3,
            fade_ms: DEFAULT_COMMANDLINE_FADE_MS,
            opacity_percent: 80,
            font_family: String::new(),
            font: iced::Font::DEFAULT,
            font_size: 11.0,
            hover_since: None,
            collapsed_at: None,
        }
    }
}

/// The drawing object a history entry tells about (a `LIST` result), bound to
/// the document it was read from: a closed tab, or a tab whose document was
/// replaced, no longer matches.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryObject {
    pub tab: u64,
    pub generation: u64,
    pub layout: String,
    pub handle: document::Handle,
}

#[derive(Clone, Debug)]
pub struct HistoryEntry {
    pub kind: EntryKind,
    pub text: String,
    /// When this entry was pushed. Used by the overlay to fade entries
    /// out after `fade_ms` (`COMMANDLINEFADETIME`). The dropdown popup
    /// ignores it and always shows the whole list.
    pub created_at: Instant,
    /// The active command step's prompt is pinned so it does not fade
    /// while the user is still working on that step. When the step
    /// completes the pin is cleared and the normal cooldown resumes.
    pub pinned: bool,
    /// The object the entry leads to, for a `LIST` result.
    pub object: Option<HistoryObject>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EntryKind {
    Command,
    Output,
    Error,
    Warning,
    Info,
    /// A row of a listing (`?` tables): drawn in a fixed-width font so its
    /// space-padded columns line up.
    Table,
}

/// Per-logical-line entry kinds for the selectable full-history editor.
/// Keeping this metadata beside the editor's plain text preserves drag
/// selection and copy while allowing the renderer to restore each entry's
/// original color.
#[derive(Clone, Debug, PartialEq, Eq)]
struct HistoryHighlightSettings {
    line_kinds: Vec<EntryKind>,
    font: iced::Font,
}

/// A stretch of the lines above the input.
enum RecentRun<'a> {
    Text(Vec<&'a HistoryEntry>),
    Row(&'a HistoryEntry),
}

fn joined(entries: &[&HistoryEntry]) -> String {
    let texts: Vec<&str> = entries.iter().map(|entry| entry.text.as_str()).collect();
    texts.join("\n")
}

#[derive(Debug)]
struct HistoryHighlighter {
    settings: HistoryHighlightSettings,
    current_line: usize,
}

impl iced::advanced::text::Highlighter for HistoryHighlighter {
    type Settings = HistoryHighlightSettings;
    type Highlight = (EntryKind, iced::Font);
    type Iterator<'a> = std::option::IntoIter<(Range<usize>, Self::Highlight)>;

    fn new(settings: &Self::Settings) -> Self {
        Self {
            settings: settings.clone(),
            current_line: 0,
        }
    }

    fn update(&mut self, settings: &Self::Settings) {
        self.settings = settings.clone();
        self.current_line = 0;
    }

    fn change_line(&mut self, line: usize) {
        self.current_line = line;
    }

    fn highlight_line(&mut self, line: &str) -> Self::Iterator<'_> {
        let kind = self
            .settings
            .line_kinds
            .get(self.current_line)
            .cloned()
            .unwrap_or(EntryKind::Output);
        self.current_line += 1;
        Some((0..line.len(), (kind, self.settings.font))).into_iter()
    }

    fn current_line(&self) -> usize {
        self.current_line
    }
}

impl CommandLine {
    /// Whether `name` is a command a LISP routine registered while running
    /// (a `c:` function after APPLOAD), rather than a built-in one.
    fn is_lisp_command(&self, name: &str) -> bool {
        self.registered_commands
            .iter()
            .any(|cmd| cmd.eq_ignore_ascii_case(name))
    }

    /// Keys typed faster than a redraw (a keyboard macro, a fast typist)
    /// lose or scramble letters: the first keys reach the command line through
    /// the global key subscription while the field is unfocused, and the next
    /// ones through the text input, which still holds the value it last drew
    /// and publishes that stale value plus the new key ("LAYISO" became
    /// "LYO"). When `input` no longer matches the field's own value, only the
    /// part the field inserted (found by the common prefix and suffix, wherever
    /// the cursor was) is appended to `input`. Returns `true` when it merged,
    /// so the caller moves the cursor to the end. At normal speed both values
    /// match and the published value is used as is.
    pub fn merge_stale_input(&self, new_value: String) -> (String, bool) {
        // The field accumulates its own keys within a batch, so its value
        // follows every value it publishes, not only the drawn text.
        let mut widget = self.rendered_input.borrow_mut();
        // A field never drawn has no stale text (input fed without a frame).
        let Some(base) = widget.as_mut().map(|drawn| std::mem::replace(drawn, new_value.clone()))
        else {
            return (new_value, false);
        };
        if self.input == base || new_value.len() <= base.len() {
            return (new_value, false);
        }
        let (b, n) = (base.as_bytes(), new_value.as_bytes());
        let mut pre = 0;
        while pre < b.len() && b[pre] == n[pre] {
            pre += 1;
        }
        let mut suf = 0;
        while suf < b.len() - pre && b[b.len() - 1 - suf] == n[n.len() - 1 - suf] {
            suf += 1;
        }
        if pre + suf != b.len() {
            return (new_value, false);
        }
        let (mut start, mut end) = (pre, n.len() - suf);
        while !new_value.is_char_boundary(start) {
            start -= 1;
        }
        while !new_value.is_char_boundary(end) {
            end += 1;
        }
        (format!("{}{}", self.input, &new_value[start..end]), true)
    }

    pub fn new() -> Self {
        let mut cl = Self::default();
        cl.history_height = HISTORY_HEIGHT_DEFAULT;
        cl.push_info(&crate::tr!("command-line", "ready"));
        cl.push_info(&crate::tr!("command-line", "hint"));
        cl
    }

    /// The command line with the built-in command names it offers.
    pub fn with_command_names(mut self, names: &'static [&'static str]) -> Self {
        self.command_names = names;
        self
    }

    pub fn submit(&mut self) -> Option<String> {
        let raw = self.input.trim().to_string();
        if raw.is_empty() {
            return None;
        }
        // Uppercase only the command verb (the first token); keep arguments
        // verbatim so case-sensitive values survive — file paths on
        // case-sensitive filesystems, identifiers, plugin command arguments.
        // Dispatch matches verbs in uppercase and each sub-command handler
        // re-uppercases its own keywords, so only free-form args are affected.
        // AutoLISP expressions starting with `(` keep their exact casing even
        // when written without whitespace (e.g. `("Hello")` or `(princ"Hi")`).
        let cmd = if raw.starts_with('(') {
            raw
        } else {
            match raw.split_once(char::is_whitespace) {
                Some((verb, rest)) => format!("{} {}", verb.to_uppercase(), rest),
                None => raw.to_uppercase(),
            }
        };
        self.push_command(&self.input.clone());
        self.input.clear();
        self.reset_autocomplete();
        Some(cmd)
    }

    /// Whether Space stays in the command buffer as a literal `' '` instead of
    /// submitting the token: active `>` toggle, or a buffer starting with `>`
    /// (typing hint stripped on submit) or `(` (LISP form kept verbatim).
    pub fn allows_literal_spaces(&self) -> bool {
        self.literal_spaces
            || self.input.starts_with('>')
            || self.input.trim_start().starts_with('(')
    }

    /// Record a successfully dispatched command for both the right-click
    /// "Repeat" menu and ↑/↓ recall. Consecutive duplicates are skipped and
    /// both lists are capped. Called from the dispatch choke point so commands
    /// from every source are captured.
    pub fn record_recent(&mut self, cmd: &str) {
        let cmd = cmd.trim();
        if cmd.is_empty() {
            return;
        }
        if self.recent_commands.last().map(|s| s.as_str()) != Some(cmd) {
            self.recent_commands.push(cmd.to_string());
            if self.recent_commands.len() > 50 {
                self.recent_commands.remove(0);
            }
        }
        if self.cmd_recall.last().map(String::as_str) != Some(cmd) {
            self.cmd_recall.push(cmd.to_string());
            if self.cmd_recall.len() > 50 {
                self.cmd_recall.remove(0);
            }
        }
        self.cancel_history_navigation();
    }

    /// Remember a token fed to a running command for the "Recent Input"
    /// submenu: newest first, case-insensitive move-to-front de-duplication,
    /// capped at `RECENT_INPUT_CAP`. Empty, overly long and entity-handle
    /// tokens are skipped (a handle is meaningless outside the pick it
    /// answered).
    pub fn record_recent_input(&mut self, token: &str) {
        let token = token.trim();
        if token.is_empty() || token.chars().count() > 40 {
            return;
        }
        let upper = token.to_uppercase();
        self.recent_inputs.retain(|t| t.to_uppercase() != upper);
        self.recent_inputs.insert(0, token.to_string());
        self.recent_inputs.truncate(RECENT_INPUT_CAP);
    }

    pub fn history_navigation_active(&self) -> bool {
        self.recall_cursor.is_some()
    }

    pub fn cancel_history_navigation(&mut self) {
        self.recall_cursor = None;
        self.recall_draft.clear();
    }

    /// Navigate to the previous command in recall history (↑).
    pub fn history_prev(&mut self) {
        if self.cmd_recall.is_empty() {
            return;
        }
        let cursor = match self.recall_cursor {
            None => {
                self.recall_draft = self.input.clone();
                self.cmd_recall.len() - 1
            }
            Some(c) if c > 0 => c - 1,
            Some(c) => c,
        };
        self.recall_cursor = Some(cursor);
        self.input = self.cmd_recall[cursor].clone();
    }

    /// Navigate to the next command in recall history (↓).
    pub fn history_next(&mut self) {
        match self.recall_cursor {
            None => {}
            Some(c) if c + 1 < self.cmd_recall.len() => {
                let next = c + 1;
                self.recall_cursor = Some(next);
                self.input = self.cmd_recall[next].clone();
            }
            Some(_) => {
                self.recall_cursor = None;
                self.input = self.recall_draft.clone();
            }
        }
    }

    pub fn push_command(&mut self, cmd: &str) {
        self.push(
            EntryKind::Command,
            format!("{COMMAND_PREFIX}{} {cmd}", t!("Command:")),
        );
    }
    /// The latest command echo shows only `cmd`: a value typed on the same
    /// line as a variable belongs to its prompt, not to the command line.
    pub fn restate_last_command(&mut self, cmd: &str) {
        if let Some(entry) = self
            .history
            .iter_mut()
            .rev()
            .find(|e| e.kind == EntryKind::Command)
        {
            entry.text = format!("{COMMAND_PREFIX}{} {cmd}", t!("Command:"));
        }
    }
    /// An answer given to the prompt just shown is written after it on the
    /// same line (`Enter new value for X <1>: 0`), as the reference echoes it.
    pub fn answer_last_prompt(&mut self, answer: &str) {
        if let Some(entry) = self
            .history
            .last_mut()
            .filter(|e| e.text.trim_end().ends_with(':'))
        {
            entry.text = format!("{} {answer}", entry.text.trim_end());
        }
    }
    pub fn push_output(&mut self, msg: &str) {
        self.push(EntryKind::Output, msg.to_string());
    }
    /// A result that tells about `object`: the history can show it in the drawing.
    pub fn push_object(&mut self, msg: &str, object: HistoryObject) {
        if self.quiet_replay > 0 {
            return;
        }
        self.push(EntryKind::Output, msg.to_string());
        if let Some(entry) = self.history.last_mut() {
            entry.object = Some(object);
        }
    }
    /// The object told about on `line` of the whole log.
    pub fn object_at_line(&self, line: usize) -> Option<&HistoryObject> {
        let mut end = 0;
        self.history
            .iter()
            .find(|entry| {
                end += entry.text.split('\n').count();
                line < end
            })?
            .object
            .as_ref()
    }
    /// One row of a space-aligned listing (`?` tables); see [`EntryKind::Table`].
    pub fn push_table(&mut self, row: &str) {
        self.push(EntryKind::Table, row.to_string());
    }
    pub fn push_error(&mut self, msg: &str) {
        self.error_revision = self.error_revision.wrapping_add(1);
        self.last_error = Some(msg.to_owned());
        self.push(EntryKind::Error, format_error(msg));
    }
    /// A typed value or keyword the prompt refused (`Requires 0 or 1 only.`,
    /// `Invalid option keyword.`): a plain line, as the reference prints it
    /// before asking again. It still counts as a failed input for automation
    /// (`last_error` / `error_revision`).
    pub fn push_rejection(&mut self, msg: &str) {
        self.error_revision = self.error_revision.wrapping_add(1);
        self.last_error = Some(msg.to_owned());
        self.push(EntryKind::Output, msg.to_string());
    }
    /// Append an error unless it is already the latest history line. Repeated
    /// retry failures should refresh the concise message, not flood history
    /// with identical copies (#498).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn push_error_once(&mut self, msg: &str) {
        self.error_revision = self.error_revision.wrapping_add(1);
        self.last_error = Some(msg.to_owned());
        let text = format_error(msg);
        if let Some(last) = self
            .history
            .last_mut()
            .filter(|entry| entry.kind == EntryKind::Error && entry.text == text)
        {
            last.created_at = Instant::now();
            return;
        }
        self.push(EntryKind::Error, text);
    }
    /// Append a warning without marking the command as failed. Automation
    /// reads `last_error` / `error_revision`, which warnings never touch.
    pub fn push_warning(&mut self, msg: &str) {
        self.push(EntryKind::Warning, format!("*{}*  {msg}", t!("Warning")));
    }
    /// A command's prompt comes here in English and is shown translated: most
    /// commands return a plain literal, whose text the catalog has (#6390).
    pub fn push_info(&mut self, msg: &str) {
        self.push(EntryKind::Info, format_info(&crate::t!(msg)));
    }

    /// Enter a quiet machine replay scope (API v13): command-line echo is
    /// suppressed until the matching [`Self::end_quiet_replay`]. Depth-
    /// counted so nested quiet replays unwind correctly; errors always
    /// surface through `push_error`.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub fn begin_quiet_replay(&mut self) {
        self.quiet_replay = self.quiet_replay.saturating_add(1);
    }

    /// Leave one quiet machine replay scope (API v13).
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub fn end_quiet_replay(&mut self) {
        self.quiet_replay = self.quiet_replay.saturating_sub(1);
    }
    fn push(&mut self, kind: EntryKind, text: String) {
        if self.quiet_replay > 0 && !matches!(kind, EntryKind::Error | EntryKind::Warning) {
            // A quiet machine replay (API v13) leaves no echo; errors pass.
            return;
        }
        crate::ui::log_file::write_line(&text);
        self.history.push(HistoryEntry {
            kind,
            text,
            created_at: Instant::now(),
            pinned: false,
            object: None,
        });
        if self.history.len() > MAX_HISTORY {
            self.history.remove(0);
        }
    }

    /// Mirror the active command step's prompt. While the step is current
    /// its history line is pinned so it does not fade; when the step
    /// changes (or the command ends, `prompt == None`) the previous line's
    /// cooldown restarts so it fades normally from now. The dispatch /
    /// step-transition code already pushes the prompt as an `Info` line, so
    /// the matching tail entry is pinned in place rather than duplicated.
    pub fn set_step_prompt(&mut self, prompt: Option<String>) {
        let prompt = prompt.map(|prompt| crate::t!(prompt).into_owned());
        if prompt == self.step_prompt {
            return;
        }
        // Release the previous pin and let its cooldown start now.
        for e in self.history.iter_mut().filter(|e| e.pinned) {
            e.pinned = false;
            e.created_at = Instant::now();
        }
        if let Some(p) = &prompt {
            let formatted = format_info(p);
            // Reuse the prompt line dispatch/step-transition just pushed;
            // otherwise add it.
            if self.history.last().map(|e| &e.text) != Some(&formatted) {
                self.push(EntryKind::Info, formatted);
            }
            if let Some(last) = self.history.last_mut() {
                last.pinned = true;
            }
        }
        self.step_prompt = prompt;
    }

    /// Mirror the active command step's clickable options so `view` can render
    /// them as buttons. Called each frame alongside [`Self::set_step_prompt`].
    pub fn set_step_options(&mut self, opts: Vec<CmdOption>) {
        self.step_options = opts;
    }

    #[cfg(any(test, feature = "test-hooks"))]
    pub fn step_options(&self) -> &[CmdOption] {
        &self.step_options
    }

    /// AUTOCOMPLETEMODE: whether typing lists matching command names.
    pub fn set_suggest_commands(&mut self, on: bool) {
        self.suggest_commands = on;
        self.reset_autocomplete();
    }

    /// Choose the kinds the suggestion list leaves out, by their bits.
    pub fn set_hidden_kinds(&mut self, kinds: u16) {
        self.hidden_kinds = kinds;
        self.reset_autocomplete();
    }

    /// Show or hide the commands' descriptions in the suggestion list.
    pub fn set_show_descriptions(&mut self, on: bool) {
        self.show_descriptions = on;
    }

    /// Whether the suggestion list shows the commands' descriptions.
    pub fn shows_descriptions(&self) -> bool {
        self.show_descriptions
    }

    pub fn set_cliprompt_lines(&mut self, n: u8) {
        self.cliprompt_lines = n.min(50);
    }

    /// COMMANDLINEFADETIME mirror (ms, 0–60000). `0` means overlay history
    /// lines never fade; the pinned step prompt still shows.
    pub fn set_commandline_fade_ms(&mut self, ms: u32) {
        self.fade_ms = ms.min(COMMANDLINE_FADE_MAX_MS);
    }

    pub fn commandline_fade_ms(&self) -> u32 {
        self.fade_ms
    }

    /// COMMANDLINEOPACITY mirror (percent, 20–100).
    pub fn set_opacity_percent(&mut self, percent: u8) {
        self.opacity_percent = percent.clamp(20, 100);
    }

    pub fn opacity_percent(&self) -> u8 {
        self.opacity_percent
    }

    /// The command line font: a family name (empty for the interface font)
    /// and a size in pixels, clamped to 8–24.
    pub fn set_font(&mut self, family: &str, size: u16) {
        if family != self.font_family {
            self.font_family = family.to_owned();
            self.font = if family.is_empty() {
                iced::Font::DEFAULT
            } else {
                iced::Font::with_family(iced::font::Family::name(family))
            };
        }
        self.font_size = f32::from(size.clamp(8, 24));
    }

    pub fn font_family(&self) -> &str {
        &self.font_family
    }

    pub fn font_size(&self) -> u16 {
        self.font_size as u16
    }

    fn fade_secs(&self) -> f32 {
        self.fade_ms as f32 / 1000.0
    }

    fn entry_visible(&self, e: &HistoryEntry) -> bool {
        if !e.pinned && self.collapsed_at.is_some_and(|at| e.created_at <= at) {
            return false;
        }
        let held = self.hover_since.is_some_and(|since| {
            since.saturating_duration_since(e.created_at).as_secs_f32() < self.fade_secs()
        });
        e.pinned
            || self.fade_ms == 0
            || held
            || e.created_at.elapsed().as_secs_f32() < self.fade_secs()
    }

    /// Hide the notification lines above the command line now instead of
    /// letting them fade: the right-click menu opens against the command
    /// line itself, so it is not left floating over an empty gap when they
    /// go (#334). Pinned lines stay; new lines show as usual. Lines that
    /// never fade stay where they are, menu or not.
    pub fn collapse_overlay_lines(&mut self) {
        if !self.keeps_lines() {
            self.collapsed_at = Some(Instant::now());
        }
    }

    /// Whether the last lines stay above the input for good: CLIPROMPTLINES of
    /// them with COMMANDLINEFADETIME 0.
    pub fn keeps_lines(&self) -> bool {
        self.fade_ms == 0 && self.cliprompt_lines > 0
    }

    /// The pointer entered or left the overlay history. Leaving restarts the
    /// fade of every line it held.
    pub fn set_history_hover(&mut self, hovered: bool) {
        if hovered {
            self.hover_since.get_or_insert_with(Instant::now);
            return;
        }
        let Some(since) = self.hover_since.take() else {
            return;
        };
        let fade = self.fade_secs();
        let now = Instant::now();
        for entry in &mut self.history {
            if since
                .saturating_duration_since(entry.created_at)
                .as_secs_f32()
                < fade
            {
                entry.created_at = now;
            }
        }
    }

    /// Height of the overlaid prompt lines currently shown above the input
    /// row (CLIPROMPTLINES, minus lines that have faded out), in pixels. Lets
    /// cursor-anchored panels stay clear of the whole command area, not just
    /// the input row.
    pub fn overlay_lines_height(&self) -> f32 {
        if self.cliprompt_lines == 0 || self.history_open {
            return 0.0;
        }
        let visible = self
            .history
            .iter()
            .filter(|e| self.entry_visible(e))
            .count()
            .min(self.cliprompt_lines as usize);
        // Text size 12 (line height ≈ 15.6) plus the 1 px padding each side.
        visible as f32 * 18.0
    }

    /// Visible overlay count respecting CLIPROMPTLINES (0–50). Used in tests.
    #[cfg(any(test, feature = "test-hooks"))]
    pub fn visible_history_count(&self) -> usize {
        if self.cliprompt_lines == 0 {
            return 0;
        }
        let visible: Vec<&HistoryEntry> = self
            .history
            .iter()
            .filter(|e| self.entry_visible(e))
            .collect();
        visible.len().min(self.cliprompt_lines as usize)
    }

    /// `true` while at least one history entry is currently visible in the
    /// overlay area (subject to CLIPROMPTLINES).
    pub fn has_visible_history(&self) -> bool {
        if self.cliprompt_lines == 0 {
            return false;
        }
        self.history.iter().any(|e| self.entry_visible(e))
    }

    /// `true` while at least one visible history entry is waiting to fade out.
    /// Used by the host app to drive an animation frame subscription only when
    /// an entry actually needs to be removed after its visible window expires.
    /// When `fade_ms == 0` (never fade) or entries are pinned, no tick is needed.
    pub fn has_expiring_history(&self) -> bool {
        if self.cliprompt_lines == 0 || self.fade_ms == 0 {
            return false;
        }
        self.history
            .iter()
            .any(|e| !e.pinned && e.created_at.elapsed().as_secs_f32() < self.fade_secs())
    }

    /// How long until the next history line that fades leaves the overlay,
    /// `None` when none is waiting to. A line shows whole until its time is
    /// up and nothing changes it before then, so the host wakes once at that
    /// moment instead of drawing every frame of the wait.
    pub fn next_history_expiry(&self) -> Option<std::time::Duration> {
        if self.cliprompt_lines == 0 || self.fade_ms == 0 {
            return None;
        }
        let fade = std::time::Duration::from_millis(u64::from(self.fade_ms));
        self.history
            .iter()
            .filter(|e| !e.pinned)
            .filter_map(|e| fade.checked_sub(e.created_at.elapsed()))
            .filter(|left| !left.is_zero())
            .min()
    }

    pub fn toggle_history(&mut self) {
        self.history_open = !self.history_open;
    }

    pub fn close_history(&mut self) {
        self.history_open = false;
    }

    /// The whole history flattened to plain text, one entry per line, for the
    /// clipboard-copy button (issue #232). Entries carry no per-line prefix
    /// beyond what `push_*` already baked into `text` (e.g. "Command: "), so
    /// the pasted block reads the same as the on-screen log.
    pub fn history_plain_text(&self) -> String {
        self.history
            .iter()
            .map(|e| e.text.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn history_highlight_settings(&self) -> HistoryHighlightSettings {
        let line_kinds = self
            .history
            .iter()
            .flat_map(|entry| {
                std::iter::repeat_n(entry.kind.clone(), entry.text.split('\n').count())
            })
            .collect();
        HistoryHighlightSettings {
            line_kinds,
            font: iced::Font::DEFAULT,
        }
    }

    /// The entries shown above the input: the most recent ones pushed within
    /// COMMANDLINEFADETIME (0 means never fade). The dropdown button keeps the
    /// full backlog reachable when the user actually wants it.
    fn recent_entries(&self, max_prompt_lines: Option<usize>) -> Vec<&HistoryEntry> {
        let mut visible: Vec<&HistoryEntry> = self
            .history
            .iter()
            .filter(|e| self.entry_visible(e))
            .collect();
        // Keep the active prompt/options immediately above the input. Commands
        // may emit informational lines while waiting for the next option; those
        // lines belong above the pinned interaction row, not below it.
        if let Some(index) = visible.iter().position(|entry| entry.pinned) {
            let pinned = visible.remove(index);
            visible.push(pinned);
        }
        // CLIPROMPTLINES == 0 means no temporary prompt lines above command window.
        let clip = max_prompt_lines.map_or(self.cliprompt_lines as usize, |m| {
            m.min(self.cliprompt_lines as usize)
        });
        visible.split_off(visible.len().saturating_sub(clip))
    }

    /// [`Self::recent_entries`] in stretches that are drawn as one: entries
    /// that are only text, or a single one with buttons beside it.
    fn recent_runs(&self, max_prompt_lines: Option<usize>) -> Vec<RecentRun<'_>> {
        let mut runs: Vec<RecentRun<'_>> = Vec::new();
        for entry in self.recent_entries(max_prompt_lines) {
            if (entry.pinned && !self.step_options.is_empty()) || entry.object.is_some() {
                runs.push(RecentRun::Row(entry));
            } else if let Some(RecentRun::Text(entries)) = runs.last_mut() {
                entries.push(entry);
            } else {
                runs.push(RecentRun::Text(vec![entry]));
            }
        }
        runs
    }

    /// The texts above the input that can be selected, each kept by the host
    /// in an editor buffer of its own.
    pub fn recent_texts(&self, max_prompt_lines: Option<usize>) -> Vec<String> {
        self.recent_runs(max_prompt_lines)
            .iter()
            .filter_map(|run| match run {
                RecentRun::Text(entries) => Some(joined(entries)),
                RecentRun::Row(_) => None,
            })
            .collect()
    }

    /// Drop every history line. The step-prompt mirror is reset too so a
    /// later step still repins correctly.
    pub fn clear_history(&mut self) {
        self.history.clear();
        self.step_prompt = None;
    }

    /// Replace the active command's context-sensitive suggestions.
    /// A new result set always resets keyboard navigation to the first item.
    pub fn set_contextual_suggestions(
        &mut self,
        suggestions: Vec<crate::command::CommandSuggestion>,
    ) {
        let changed = self
            .contextual_suggestions
            .iter()
            .map(|entry| entry.value.as_str())
            .ne(suggestions.iter().map(|entry| entry.value.as_str()));

        self.contextual_suggestions = suggestions;

        if changed {
            self.reset_autocomplete();
        }
    }

    pub fn clear_contextual_suggestions(&mut self) {
        self.contextual_suggestions.clear();
        self.reset_autocomplete();
    }

    /// Clear transient autocomplete navigation state (cursor, preserved typed
    /// query, and per-query collapse overrides) when the user edits the input.
    pub fn reset_autocomplete(&mut self) {
        self.autocomplete_cursor = None;
        self.autocomplete_needle.clear();
        self.collapsed_this_query.clear();
        self.cursor_list_closed_for = None;
    }

    /// The text the suggestion list is for: what was typed, not the
    /// highlighted name the arrows wrote into the input.
    fn list_input(&self) -> &str {
        if self.autocomplete_cursor.is_some() && !self.autocomplete_needle.is_empty() {
            &self.autocomplete_needle
        } else {
            self.input.trim()
        }
    }

    /// The query string currently driving autocomplete matching.
    pub fn active_autocomplete_query(&self) -> &str {
        self.list_input()
    }

    pub fn has_contextual_suggestions(&self) -> bool {
        !self.contextual_suggestions.is_empty()
    }

    /// Replace the drawing names found for `input`.
    pub fn set_content_matches(&mut self, input: &str, matches: Vec<ContentMatch>) {
        self.content_input = input.trim().to_string();
        self.content_matches = matches;
    }

    /// The drawing names the popup shows under the command names: none
    /// while a command offers its own suggestions, or when they were found
    /// for other text than the input has now.
    pub fn content_rows(&self) -> &[ContentMatch] {
        if !self.suggest_commands
            || !self.contextual_suggestions.is_empty()
            || self.content_input != self.list_input()
        {
            return &[];
        }
        &self.content_matches
    }

    fn popup_rows(&self) -> Vec<PopupRow> {
        if !self.contextual_suggestions.is_empty() {
            return self
                .contextual_suggestions
                .iter()
                .enumerate()
                .map(|(idx, entry)| PopupRow::Command {
                    name: entry.value.clone(),
                    contextual_index: Some(idx),
                })
                .collect();
        }
        if !self.suggest_commands {
            return Vec::new();
        }

        let needle = self.list_input();
        let (commands, sysvars) = ranked_commands_and_variables(
            needle,
            self.command_names,
            &self.dynamic_commands,
            &self.command_aliases,
            &self.recent_commands,
        );
        let content = self.content_rows();

        let group_count = |group: SuggestionGroup| -> usize {
            match group {
                _ if self.hidden_kinds & group.bit() != 0 => 0,
                SuggestionGroup::SystemVariable => sysvars.len(),
                _ => content
                    .iter()
                    .filter(|item| SuggestionGroup::from_content_kind(item.kind) == group)
                    .count(),
            }
        };
        let first_non_empty_group = SuggestionGroup::ALL
            .iter()
            .copied()
            .find(|&group| group_count(group) > 0);

        let mut rows = Vec::with_capacity(commands.len() + sysvars.len() + content.len() + 4);
        let shown = if self.hidden_kinds & COMMANDS_BIT == 0 { &commands[..] } else { &[] };
        for name in shown {
            rows.push(PopupRow::Command {
                name: name.clone(),
                contextual_index: None,
            });
        }

        for group in SuggestionGroup::ALL {
            let count = group_count(group);
            if count == 0 {
                continue;
            }
            let expanded = self.expanded_groups.contains(&group)
                || (commands.is_empty()
                    && first_non_empty_group == Some(group)
                    && !self.collapsed_this_query.contains(&group));
            rows.push(PopupRow::GroupHeader {
                group,
                count,
                expanded,
            });
            if expanded {
                match group {
                    SuggestionGroup::SystemVariable => {
                        for var in &sysvars {
                            rows.push(PopupRow::SystemVariable(var.clone()));
                        }
                    }
                    _ => {
                        for item in content
                            .iter()
                            .filter(|item| SuggestionGroup::from_content_kind(item.kind) == group)
                        {
                            rows.push(PopupRow::Content(item.clone()));
                        }
                    }
                }
            }
        }
        rows
    }

    /// The row Enter takes before the arrow keys chose one. A layer only when
    /// its name starts with the text: layer names are made of common words, and
    /// Enter on a word that is no command would otherwise move the work to
    /// another layer. None while the commands are left out: Enter then runs
    /// the typed command, which the list does not show.
    fn default_cursor(&self, rows: &[PopupRow]) -> Option<usize> {
        if self.contextual_suggestions.is_empty() && self.hidden_kinds & COMMANDS_BIT != 0 {
            return None;
        }
        let first = rows
            .iter()
            .position(|row| !matches!(row, PopupRow::GroupHeader { .. }))
            .unwrap_or(0);
        match rows.get(first)? {
            PopupRow::Content(item) if item.kind == ContentKind::Layer => {
                let text = self.list_input().to_uppercase();
                item.name.to_uppercase().starts_with(&text).then_some(first)
            }
            _ => Some(first),
        }
    }

    fn active_cursor(&self, rows: &[PopupRow]) -> Option<usize> {
        if rows.is_empty() {
            return None;
        }
        self.autocomplete_cursor
            .map(|c| c.min(rows.len() - 1))
            .or_else(|| self.default_cursor(rows))
    }

    fn sync_input_to_row(&mut self, row: &PopupRow) {
        if !self.contextual_suggestions.is_empty() || self.autocomplete_needle.is_empty() {
            return;
        }
        match row {
            PopupRow::Command {
                name,
                contextual_index: None,
            }
            | PopupRow::SystemVariable(name) => {
                self.input = name.clone();
            }
            PopupRow::Content(_)
            | PopupRow::GroupHeader { .. }
            | PopupRow::Command {
                contextual_index: Some(_),
                ..
            } => {
                self.input = self.autocomplete_needle.clone();
            }
        }
    }

    /// Expand or collapse a suggestion group (#4695). When `select_first_child`
    /// is true (e.g. pressing Enter on a collapsed header), expanding also
    /// highlights the group's first item and writes it into `self.input`.
    pub fn toggle_suggestion_group(&mut self, group: SuggestionGroup, select_first_child: bool) {
        let rows = self.popup_rows();
        let old_len = rows.len();
        let old_header_idx = rows.iter().position(|row| {
            matches!(row, PopupRow::GroupHeader { group: g, .. } if *g == group)
        });
        let was_expanded = old_header_idx.is_some_and(|idx| {
            matches!(rows[idx], PopupRow::GroupHeader { expanded: true, .. })
        });
        if was_expanded {
            self.expanded_groups.remove(&group);
            self.collapsed_this_query.insert(group);
            let new_rows = self.popup_rows();
            if let (Some(cursor), Some(old_idx)) = (self.autocomplete_cursor, old_header_idx) {
                if cursor >= old_idx {
                    if let Some(header_idx) = new_rows.iter().position(|row| {
                        matches!(row, PopupRow::GroupHeader { group: g, .. } if *g == group)
                    }) {
                        self.autocomplete_cursor = Some(header_idx);
                        self.sync_input_to_row(&new_rows[header_idx]);
                    } else {
                        self.reset_autocomplete();
                    }
                }
            }
        } else {
            self.collapsed_this_query.remove(&group);
            self.expanded_groups.insert(group);
            let new_rows = self.popup_rows();
            let header_idx = new_rows.iter().position(|row| {
                matches!(row, PopupRow::GroupHeader { group: g, .. } if *g == group)
            });
            if select_first_child {
                if let Some(header_idx) = header_idx {
                    let child_idx = header_idx + 1;
                    if child_idx < new_rows.len()
                        && !matches!(new_rows[child_idx], PopupRow::GroupHeader { .. })
                    {
                        if self.autocomplete_cursor.is_none() {
                            self.autocomplete_needle = self.input.trim().to_string();
                        }
                        self.autocomplete_cursor = Some(child_idx);
                        self.sync_input_to_row(&new_rows[child_idx]);
                    }
                }
            } else if let (Some(cursor), Some(old_idx)) = (self.autocomplete_cursor, old_header_idx) {
                if cursor > old_idx {
                    let inserted = new_rows.len().saturating_sub(old_len);
                    self.autocomplete_cursor = Some((cursor + inserted).min(new_rows.len().saturating_sub(1)));
                }
            }
        }
    }

    /// The highlighted drawing name, when the highlight is on one.
    pub fn selected_content(&self) -> Option<ContentMatch> {
        let rows = self.popup_rows();
        let index = self.active_cursor(&rows)?;
        match rows.get(index) {
            Some(PopupRow::Content(item)) => Some(item.clone()),
            _ => None,
        }
    }

    /// The highlighted group header, when keyboard navigation rests on one.
    pub fn selected_group_header(&self) -> Option<SuggestionGroup> {
        let rows = self.popup_rows();
        let index = self.active_cursor(&rows)?;
        match rows.get(index) {
            Some(PopupRow::GroupHeader { group, .. }) => Some(*group),
            _ => None,
        }
    }

    fn step_autocomplete(&mut self, forward: bool) -> bool {
        if self.autocomplete_cursor.is_none() {
            self.autocomplete_needle = self.input.trim().to_string();
        }
        let rows = self.popup_rows();
        let len = rows.len();
        if len == 0 {
            return false;
        }
        let current = self.active_cursor(&rows).unwrap_or(0);
        let next = if forward {
            if current + 1 < len { current + 1 } else { 0 }
        } else if current == 0 {
            len - 1
        } else {
            current - 1
        };
        self.autocomplete_cursor = Some(next);
        self.sync_input_to_row(&rows[next]);
        true
    }

    /// Move the autocomplete highlight up one entry and reflect it in `input`.
    /// Wraps to the last match.
    pub fn autocomplete_prev(&mut self) -> bool {
        self.step_autocomplete(false)
    }

    /// Move the autocomplete highlight down one entry and reflect it in `input`.
    /// Wraps to the first match.
    pub fn autocomplete_next(&mut self) -> bool {
        self.step_autocomplete(true)
    }

    /// The command or system-variable name highlighted in the autocomplete
    /// popup. Before any arrow-key navigation the first selectable match is
    /// pre-selected, so Enter runs that entry — never a different command
    /// resolved through another path.
    pub fn selected_suggestion(&self) -> Option<String> {
        let rows = self.popup_rows();
        let index = self.active_cursor(&rows)?;
        match rows.get(index) {
            Some(PopupRow::Command { name, .. } | PopupRow::SystemVariable(name)) => {
                Some(name.clone())
            }
            _ => None,
        }
    }

    /// Visible command and system-variable suggestions for the current query.
    /// Includes loaded plugins' commands (#272).
    pub fn autocomplete_matches(&self) -> Vec<String> {
        self.popup_rows()
            .into_iter()
            .filter_map(|row| match row {
                PopupRow::Command { name, .. } | PopupRow::SystemVariable(name) => Some(name),
                PopupRow::GroupHeader { .. } | PopupRow::Content(_) => None,
            })
            .collect()
    }

    /// Up to 5 visible rows windowed around the active cursor for the
    /// cursor-anchored dynamic prompt overlay, plus the highlighted offset.
    pub fn dynamic_prompt_rows(&self) -> (Vec<CursorRow>, usize) {
        let rows = self.popup_rows();
        if rows.is_empty() {
            return (Vec::new(), 0);
        }
        let cursor = self.active_cursor(&rows).unwrap_or(0);
        let first = cursor.saturating_sub(4);
        let rows = rows
            .into_iter()
            .skip(first)
            .take(5)
            .map(|row| match row {
                // A user's command keeps its picture to the command line's
                // list: the canvas draws only icon art.
                PopupRow::Command { name, contextual_index } => CursorRow {
                    icon: self
                        .icon_by(&name, crate::ui::command_table::canvas_icon)
                        .filter(|icon| !crate::ui::user_commands::is_own_art(icon)),
                    label: name.clone(),
                    summary: (contextual_index.is_none() && self.show_descriptions)
                        .then(|| self.summary_of(&name))
                        .flatten(),
                    pick: CommandLineMsg::SuggestionPick(name),
                },
                PopupRow::SystemVariable(name) => CursorRow {
                    icon: crate::ui::command_table::canvas_icon(&name)
                        .or_else(|| crate::ui::command_table::canvas_icon("SETVAR")),
                    label: name.clone(),
                    summary: crate::command::command_summary(&name).filter(|_| self.show_descriptions).map(Into::into),
                    pick: CommandLineMsg::SuggestionPick(name),
                },
                PopupRow::Content(item) => CursorRow {
                    icon: crate::ui::command_table::canvas_icon(item.kind.icon_command()),
                    label: item.name.clone(),
                    summary: None,
                    pick: CommandLineMsg::ContentSuggestionPick(item),
                },
                PopupRow::GroupHeader {
                    group,
                    count,
                    expanded,
                } => {
                    let arrow = if expanded { "▾" } else { "▸" };
                    CursorRow {
                        icon: crate::ui::command_table::canvas_icon(group.icon_command()),
                        label: format!("{arrow} {} ({count})", group.label()),
                        summary: None,
                        pick: CommandLineMsg::ToggleSuggestionGroup(group),
                    }
                }
            })
            .collect();
        (rows, cursor - first)
    }

    /// Close the list at the cursor and keep what is typed. The next edit
    /// opens it again.
    pub fn close_cursor_list(&mut self) {
        self.cursor_list_closed_for = Some(self.input.clone());
    }

    /// Whether the list at the cursor was closed for what is typed now.
    pub fn cursor_list_closed(&self) -> bool {
        self.cursor_list_closed_for.as_deref() == Some(self.input.as_str())
    }

    /// The icon of command `name`: its own, its alias target's, the user's
    /// command's picture, or the LISP command icon.
    fn command_icon(&self, name: &str) -> Option<&'static [u8]> {
        self.icon_by(name, crate::ui::command_table::command_icon)
    }

    /// [`Self::command_icon`] with `look` as the table lookup.
    fn icon_by(
        &self,
        name: &str,
        look: fn(&str) -> Option<&'static [u8]>,
    ) -> Option<&'static [u8]> {
        look(name)
            .or_else(|| self.command_aliases.get(name).and_then(|target| look(target)))
            .or_else(|| crate::ui::user_commands::face(name).map(|(_, icon)| icon))
            .or_else(|| self.is_lisp_command(name).then_some(LISP_COMMAND_ICON))
    }

    /// What command `name` does: the customization's Help text for it, else
    /// the first line of its help page.
    fn summary_of(&self, name: &str) -> Option<std::borrow::Cow<'static, str>> {
        let target = self.command_aliases.get(name).map_or(name, String::as_str);
        if let Some(own) = crate::ui::user_commands::help(target) {
            return Some(own.into());
        }
        crate::command::command_summary(target)
            .or_else(|| self.is_lisp_command(name).then_some(LISP_COMMAND_SUMMARY))
            .map(Into::into)
    }

    /// Inline completion tail shown after the user's typed prefix in the
    /// command-line input (#4695). Returns `None` while navigating with arrows
    /// (since `input` already holds the highlighted name) or when nothing
    /// completes the current prefix.
    pub fn inline_completion(&self) -> Option<String> {
        if self.autocomplete_cursor.is_some()
            || self.history_navigation_active()
            || self.input.is_empty()
            || self.input.starts_with(char::is_whitespace)
        {
            return None;
        }
        let top = self
            .selected_suggestion()
            .or_else(|| self.selected_content().map(|item| item.name))?;
        if let Some(suffix) = completion_suffix(&self.input, &top) {
            return Some(suffix.to_string());
        }
        if self.contextual_suggestions.is_empty() {
            let trimmed = self.input.trim();
            if !top.eq_ignore_ascii_case(trimmed)
                && self
                    .command_aliases
                    .get(&trimmed.to_uppercase())
                    .is_some_and(|target| target == &top)
            {
                return Some(format!(" ({top})"));
            }
        }
        None
    }

    /// [`ranked_matches`] for `needle` with the commands this session ran
    /// most often first among equals: what the popup lists and what Enter
    /// completes a partial name to (#4695).
    pub fn ranked(&self, needle: &str) -> Vec<String> {
        ranked_matches_used(
            needle,
            self.command_names,
            &self.dynamic_commands,
            &self.command_aliases,
            &self.recent_commands,
        )
    }

    /// The Command History pallet: the whole log in one read-only editor
    /// (select across lines, Ctrl+C), with Copy and Clear, filling the
    /// pallet. It stays open beside the drawing or in a window of its own.
    /// The Command History palette: a toolbar (copy, clear) over the log.
    pub fn history_panel<'a>(
        &'a self,
        history_content: &'a text_editor::Content,
        width: f32,
        chrome: crate::ui::dock::Chrome,
    ) -> Element<'a, Message> {
        let title_bar = crate::ui::dock::title_bar(
            crate::ui::dock::PanelId::CommandHistory,
            t!("Command History").into_owned(),
            chrome,
        );
        use crate::ui::kit;
        use crate::ui::style::{chrome, kit_metrics as km};
        let log = text_editor(history_content)
            .on_action(|v0| Message::CommandHistory(CommandHistoryMsg::Edit(v0)))
            .size(crate::ui::style::text::UI)
            .line_height(crate::ui::style::text::line())
            .padding(0)
            .height(Length::Shrink)
            .highlight_with::<HistoryHighlighter>(
                self.history_highlight_settings(),
                history_highlight_format,
            )
            .style(|theme: &Theme, _status| text_editor::Style {
                background: Background::Color(chrome::surface(theme)),
                border: Border::default(),
                placeholder: chrome::muted(theme),
                value: chrome::text(theme),
                selection: chrome::accent(theme).scale_alpha(HISTORY_SELECTION_ALPHA),
            });
        // The log scrolls like a palette's grid, kept at its newest line.
        let log = scrollable(container(log).padding(iced::Padding {
            left: km::GRID_INSET_L,
            right: km::GRID_INSET_R,
            ..iced::Padding::ZERO
        }))
        .height(Length::Fill)
        .direction(scrollable::Direction::Vertical(
            scrollable::Scrollbar::new()
                .width(km::SCROLLBAR_W)
                .scroller_width(km::SCROLL_THUMB_W)
                .margin(0),
        ))
        .style(kit::scroll_style)
        .anchor_bottom();
        let object = self.object_at_line(history_content.cursor().position.line);
        let tools = kit::toolbar(vec![
            kit::tool_button(
                kit::tool_icon(crate::ui::icons::zoom_icon()),
                t!("Zoom Object").into_owned(),
                object.map(|o| Message::CommandHistory(CommandHistoryMsg::ShowObject(o.clone()))),
                false,
            ),
            kit::tool_button(
                kit::tool_icon(crate::ui::icons::COPY),
                t!("Copy").into_owned(),
                Some(Message::CommandHistory(CommandHistoryMsg::Copy)),
                false,
            ),
            kit::tool_button(
                kit::tool_icon(crate::ui::icons::TRASH),
                t!("Clear").into_owned(),
                Some(Message::CommandHistory(CommandHistoryMsg::Clear)),
                false,
            ),
        ]);
        kit::palette(
            title_bar,
            column![tools, Space::new().height(km::TOOL_GAP), log],
            width,
        )
    }

    /// The suggestion list: command names that match the typed prefix and
    /// collapsible groups of system variables and drawing names under them.
    /// Each row is a button that runs, fills or toggles its group. The caller
    /// places it above the input row, or under it while the command line
    /// floats in the upper half of the drawing.
    pub fn suggestions(&self, show_autocomplete: bool) -> Element<'_, Message> {
        if !show_autocomplete {
            return container(column![]).height(0).into();
        }
        let rows = self.popup_rows();
        if rows.is_empty() {
            return container(column![]).height(0).into();
        }
        let cursor = self.active_cursor(&rows);
        let row_count = rows.len();
        let mut col = column![].spacing(0).width(Length::Fill);
        let mut saw_command = false;
        let mut saw_group = false;
        let indented_pad = Padding {
            top: ROW_PAD[0],
            right: ROW_PAD[1],
            bottom: ROW_PAD[0],
            left: ROW_PAD[1] + 14.0,
        };

        for (idx, row_item) in rows.into_iter().enumerate() {
            let is_selected = cursor == Some(idx);
            match row_item {
                PopupRow::Command {
                    name,
                    contextual_index,
                } => {
                    saw_command = true;
                    let details = contextual_index.and_then(|i| self.contextual_suggestions.get(i));
                    let mut label = row![].spacing(ITEM_GAP).align_y(iced::Center);
                    if let Some(details) = details {
                        if let Some(visible) = details.visible {
                            label = label.push(crate::ui::icons::semantic(
                                crate::ui::icons::layer_visible(visible),
                                14.0,
                            ));
                        }
                        if let Some(frozen) = details.frozen {
                            label = label.push(crate::ui::icons::semantic(
                                crate::ui::icons::layer_freeze(frozen),
                                14.0,
                            ));
                        }
                        if let Some(locked) = details.locked {
                            label = label.push(crate::ui::icons::semantic(
                                crate::ui::icons::layer_lock(locked),
                                14.0,
                            ));
                        }
                        if let Some(color) = details.color {
                            label = label.push(suggestion_swatch(&color));
                        }
                    } else {
                        let icon_bytes = self.command_icon(&name);
                        let icon: Element<'_, Message> = match icon_bytes {
                            Some(bytes) => crate::ui::icons::semantic(bytes, 14.0),
                            None => Space::new().width(ICON_SLOT).into(),
                        };
                        label = label.push(icon);
                    }

                    label = label.push(text(name.clone()).size(ui_text::UI));
                    if details.is_none() && self.show_descriptions {
                        if let Some(summary) = self.summary_of(&name) {
                            label = label
                                .align_y(iced::Top)
                                .push(suggestion_summary(summary, is_selected));
                        }
                    }

                    let row_btn = button(label)
                        .on_press(Message::CommandLine(CommandLineMsg::SuggestionPick(name)))
                        .width(Length::Fill)
                        .clip(true)
                        .padding(ROW_PAD)
                        .style(move |theme: &Theme, status| {
                            suggestion_row_style(theme, status, is_selected)
                        });
                    col = col.push(row_btn);
                }
                PopupRow::GroupHeader {
                    group,
                    count,
                    expanded,
                } => {
                    if saw_command && !saw_group {
                        col = col.push(rule::horizontal(1));
                    }
                    saw_group = true;
                    let chevron = if expanded {
                        crate::ui::icons::themed_arrow_down(10.0)
                    } else {
                        crate::ui::icons::themed_arrow_right(10.0)
                    };
                    let icon: Element<'_, Message> =
                        match crate::ui::command_table::command_icon(group.icon_command()) {
                            Some(bytes) => crate::ui::icons::semantic(bytes, 13.0),
                            None => Space::new().width(ICON_SLOT).into(),
                        };
                    let header = row![
                        chevron,
                        icon,
                        text(format!("{} ({count})", group.label())).size(ui_text::UI),
                    ]
                    .spacing(ITEM_GAP)
                    .align_y(iced::Center);
                    let header_btn = button(header)
                        .on_press(Message::CommandLine(CommandLineMsg::ToggleSuggestionGroup(
                            group,
                        )))
                        .width(Length::Fill)
                        .clip(true)
                        .padding(ROW_PAD)
                        .style(move |theme: &Theme, status| {
                            suggestion_group_header_style(theme, status, is_selected)
                        });
                    col = col.push(header_btn);
                }
                PopupRow::SystemVariable(var) => {
                    let icon: Element<'_, Message> =
                        match crate::ui::command_table::command_icon(&var)
                            .or_else(|| crate::ui::command_table::command_icon("SETVAR"))
                        {
                            Some(bytes) => crate::ui::icons::semantic(bytes, 14.0),
                            None => Space::new().width(ICON_SLOT).into(),
                        };
                    let mut label = row![icon, text(var.clone()).size(ui_text::UI)]
                        .spacing(ITEM_GAP)
                        .align_y(iced::Center);
                    if let Some(summary) = crate::command::command_summary(&var)
                        .filter(|_| self.show_descriptions)
                    {
                        label = label
                            .align_y(iced::Top)
                            .push(suggestion_summary(summary, is_selected));
                    }
                    let row_btn = button(label)
                        .on_press(Message::CommandLine(CommandLineMsg::SuggestionPick(var)))
                        .width(Length::Fill)
                        .clip(true)
                        .padding(indented_pad)
                        .style(move |theme: &Theme, status| {
                            suggestion_row_style(theme, status, is_selected)
                        });
                    col = col.push(row_btn);
                }
                PopupRow::Content(item) => {
                    let icon: Element<'_, Message> =
                        match crate::ui::command_table::command_icon(item.kind.icon_command()) {
                            Some(bytes) => crate::ui::icons::semantic(bytes, 14.0),
                            None => Space::new().width(ICON_SLOT).into(),
                        };
                    let mut label = row![icon].spacing(ITEM_GAP).align_y(iced::Center);
                    if let Some(color) = &item.color {
                        label = label.push(suggestion_swatch(color));
                    }
                    label = label
                        .push(text(item.name.clone()).size(ui_text::UI))
                        .push(suggestion_summary(item.kind.label(), is_selected));
                    let row_btn = button(label)
                        .on_press(Message::CommandLine(CommandLineMsg::ContentSuggestionPick(
                            item,
                        )))
                        .width(Length::Fill)
                        .padding(indented_pad)
                        .style(move |theme: &Theme, status| {
                            suggestion_row_style(theme, status, is_selected)
                        });
                    col = col.push(row_btn);
                }
            }
        }

        let body: Element<'_, Message> = if row_count > 12 {
            scrollable(col)
                .height(Length::Fixed(300.0))
                .direction(scrollable::Direction::Vertical(
                    scrollable::Scrollbar::new()
                        .width(km::SCROLLBAR_W)
                        .scroller_width(km::SCROLL_THUMB_W)
                        .margin(0),
                ))
                .style(crate::ui::kit::scroll_style)
                .into()
        } else {
            col.into()
        };
        let box_container = container(body)
            .style(container::bordered_box)
            .width(Length::Fill);

        // A right-click on the list is Enter, as it is on the drawing
        // under it: the list never swallows the click that confirms.
        iced::widget::mouse_area(box_container)
            .on_right_press(Message::CommandLine(CommandLineMsg::Submit))
            .into()
    }

    /// Lines above the input as one text that can be selected and copied.
    /// `content` is the host's buffer of it; a line that faded since the last
    /// update is still in there.
    fn recent_text<'a>(
        &'a self,
        run: usize,
        entries: &[&HistoryEntry],
        content: Option<&'a text_editor::Content>,
    ) -> Element<'a, Message> {
        let Some(content) = content else {
            return text(joined(entries)).size(self.font_size).font(self.font).into();
        };
        let line_kinds = entries
            .iter()
            .flat_map(|e| std::iter::repeat_n(e.kind.clone(), e.text.split('\n').count()))
            .collect();
        text_editor(content)
            .on_action(move |action| {
                Message::CommandHistory(CommandHistoryMsg::Recent(run, action))
            })
            // Only copying is for the text. Every other key goes on to the
            // command line, as it does from the drawing.
            .key_binding(|press| match text_editor::Binding::<Message>::from_key_press(press) {
                Some(text_editor::Binding::Copy) => {
                    content.selection().map(|_| text_editor::Binding::Copy)
                }
                _ => None,
            })
            .size(self.font_size)
            .font(self.font)
            .padding(0)
            .height(Length::Shrink)
            .highlight_with::<HistoryHighlighter>(
                HistoryHighlightSettings {
                    line_kinds,
                    font: self.font,
                },
                history_highlight_format,
            )
            .style(|theme: &Theme, _status| text_editor::Style {
                background: Background::Color(iced::Color::TRANSPARENT),
                border: Border::default(),
                placeholder: crate::ui::style::readable::hint_text(theme),
                value: crate::ui::style::chrome::text(theme),
                selection: crate::ui::style::chrome::accent(theme).scale_alpha(0.5),
            })
            .into()
    }

    pub fn view<'a>(
        &'a self,
        max_prompt_lines: Option<usize>,
        show_autocomplete: bool,
        show_inline_completion: bool,
        dyn_capturing: bool,
        history_content: &'a text_editor::Content,
        recent_content: &'a [text_editor::Content],
        window_height: f32,
        control_enabled: bool,
        control_busy: bool,
        pick_pending: bool,
        graph_open: bool,
        history_below: bool,
    ) -> Element<'a, Message> {
        let recent_runs = self.recent_runs(max_prompt_lines);
        let has_recent_history = !recent_runs.is_empty();
        let mut recent_texts = recent_content.iter();
        let history_rows = recent_runs
            .into_iter()
            .enumerate()
            .fold(column![].spacing(0), |col, (run, stretch)| {
                let entry = match stretch {
                    RecentRun::Row(entry) => entry,
                    RecentRun::Text(entries) => {
                        let content = recent_texts.next();
                        return col.push(
                            container(self.recent_text(run, &entries, content)).padding(LINE_PAD),
                        );
                    }
                };
                let kind = entry.kind.clone();
                let is_emphasized = matches!(kind, EntryKind::Error | EntryKind::Warning);
                let entry_text = |value: String| {
                    let mut txt = text(value).size(self.font_size).font(self.font).style({
                        let kind = kind.clone();
                        move |theme: &Theme| iced::widget::text::Style {
                            color: Some(history_color(theme, &kind)),
                        }
                    });
                    if is_emphasized {
                        txt = txt.font(iced::Font {
                            weight: iced::font::Weight::Bold,
                            ..self.font
                        });
                    } else if kind == EntryKind::Table {
                        txt = txt.font(iced::Font::MONOSPACE);
                    }
                    txt
                };
                // The current step's prompt is the single pinned line. When the
                // step offers options, render them as clickable buttons inline
                // beside the prompt text — so options need never be typed and
                // don't clutter the prompt string itself. (#304) The buttons
                // already name every choice, so the prompt's own "[A / B / …]"
                // listing is dropped here (the history log keeps the full text).
                if entry.pinned && !self.step_options.is_empty() {
                    let shown = strip_option_listing(&entry.text, &self.step_options);
                    let mut r = row![entry_text(shown)]
                        .spacing(ITEM_GAP)
                        .align_y(iced::Center);
                    for opt in &self.step_options {
                        // The letters to type are drawn in the accent colour,
                        // so the short form of each option can be seen.
                        let (before, short, after) = option_shortcut(&opt.label);
                        let part = |s: &str| {
                            text(s.to_string())
                                .size(ui_text::UI)
                                .wrapping(iced::widget::text::Wrapping::None)
                        };
                        let accent = |theme: &Theme| iced::widget::text::Style {
                            color: Some(crate::ui::style::chrome::accent(theme)),
                        };
                        // A translated label whose capitals are not what is
                        // typed shows the keyword itself instead.
                        let keyword = opt.keyword.to_uppercase();
                        let short_upper = short.to_uppercase();
                        // A finishing button (Enter) has nothing to type,
                        // so no letters are marked.
                        let label = if keyword.is_empty() {
                            row![part(&opt.label)]
                        } else if !short.is_empty()
                            && (keyword.starts_with(&short_upper)
                                || short_upper.starts_with(&keyword))
                        {
                            row![part(before), part(short).style(accent), part(after)]
                        } else {
                            row![
                                part(&opt.label),
                                part(&format!(" ({keyword})")).style(accent)
                            ]
                        };
                        let btn = button(label)
                            .on_press(Message::CommandLine(CommandLineMsg::OptionPick(opt.keyword.clone())))
                            .padding(PILL_PAD)
                            .style(|theme: &Theme, status| {
                                let pair = if matches!(
                                    status,
                                    button::Status::Hovered | button::Status::Pressed
                                ) {
                                    iced::theme::palette::Pair::new(
                                        crate::ui::style::chrome::lit(theme),
                                        crate::ui::style::chrome::strong(theme),
                                    )
                                } else {
                                    iced::theme::palette::Pair::new(
                                        crate::ui::style::chrome::surface_raised(theme),
                                        crate::ui::style::chrome::text(theme),
                                    )
                                };
                                button::Style {
                                    background: Some(Background::Color(pair.color)),
                                    text_color: pair.text,
                                    border: Border {
                                        color: crate::ui::style::chrome::border(theme),
                                        width: km::line(),
                                        radius: 3.0.into(),
                                    },
                                    ..Default::default()
                                }
                            });
                        r = r.push(btn);
                    }
                    // Labels stay on one line and the row wraps instead, so a
                    // long option ("Select Multiple Text") moves to the next
                    // line rather than being squeezed until its text spills
                    // out of its border.
                    col.push(container(r.wrap().vertical_spacing(BUTTON_GAP)).padding(LINE_PAD))
                } else if let Some(object) = &entry.object {
                    // A LIST result: the button beside it lights the object
                    // under the pointer and zooms to it on a click.
                    let go = button(crate::ui::icons::themed(crate::ui::icons::zoom_icon(), 11.0))
                        .on_press(Message::CommandHistory(CommandHistoryMsg::ShowObject(object.clone())))
                        .style(header_btn_style)
                        .padding(0);
                    let go = iced::widget::mouse_area(go)
                        .on_enter(Message::CommandHistory(CommandHistoryMsg::LightObject(Some(object.clone()))))
                        .on_exit(Message::CommandHistory(CommandHistoryMsg::LightObject(None)));
                    let line = row![go, entry_text(entry.text.clone())].spacing(ITEM_GAP);
                    col.push(container(line).padding(LINE_PAD))
                } else {
                    col
                }
            });
        // Literal-space toggle: while active, every line behaves as if it
        // started with `>` — Space stays in the line instead of submitting, so
        // arguments with spaces (text strings, paths, `UCS Z 90` as one line,
        // or LISP forms `( ... )`) can be typed. Lasts until toggled off or the
        // app closes (a lit toggle carried across sessions left Space "broken",
        // #3646); a hand-typed leading `>` or `(` lights the button too (one
        // line only).
        let literal_active = self.allows_literal_spaces();
        let literal_btn = button(crate::ui::icons::themed(crate::ui::icons::SPACE, km::BAR_ICON))
            .on_press(Message::CommandLine(CommandLineMsg::LiteralToggle))
            .padding(BUTTON_PAD)
            .style(move |theme: &Theme, status| {
                let pair = if literal_active {
                    iced::theme::palette::Pair::new(
                        crate::ui::style::chrome::lit(theme),
                        crate::ui::style::chrome::strong(theme),
                    )
                } else if matches!(status, button::Status::Hovered | button::Status::Pressed) {
                    iced::theme::palette::Pair::new(
                        crate::ui::style::chrome::hover(theme),
                        crate::ui::style::chrome::strong(theme),
                    )
                } else {
                    iced::theme::palette::Pair::new(
                        crate::ui::style::chrome::surface_raised(theme),
                        crate::ui::style::chrome::text(theme),
                    )
                };
                button::Style {
                    background: Some(Background::Color(pair.color)),
                    text_color: pair.text,
                    border: Border {
                        color: crate::ui::style::chrome::border(theme),
                        width: km::line(),
                        radius: 3.0.into(),
                    },
                    ..Default::default()
                }
            });
        let literal_btn = crate::ui::kit::tooltip(
            literal_btn,
            crate::tr!("command-line", "literal-spaces"),
            crate::ui::kit::TipPosition::Top,
        );
        // While dynamic input is capturing keystrokes, the command-line
        // text field is left without an `on_input` handler so it can't
        // grab focus or swallow numeric keys — those flow through the
        // global key subscription into the dynamic-input fields instead.
        // No fixed "Command:" label beside the field: idle, the empty field says
        // what it is for; in a command, the step prompt sits above it (#3768).
        let placeholder = if self.step_prompt.is_none() {
            crate::tr!("ribbon-menu", "search-placeholder")
        } else {
            Default::default()
        };
        self.rendered_input.replace(Some(self.input.clone()));
        let mut input = text_input(&placeholder, &self.input).id(cmd_input_id());
        if !dyn_capturing {
            input = input
                .on_input(Message::CommandInput)
                .on_paste(|buffer| {
                    if is_svg_markup(&buffer) {
                        Message::CommandLine(CommandLineMsg::PasteMarkup)
                    } else {
                        Message::CommandInput(buffer)
                    }
                })
                .on_submit(Message::CommandLine(CommandLineMsg::Submit));
        }
        let input = input
            .size(self.font_size)
            .font(self.font)
            .padding(Padding {
                top: 4.0,
                right: 30.0,
                bottom: 4.0,
                left: 6.0,
            })
            .style(|theme: &Theme, status| text_input::Style {
                value: text_color(theme),
                ..text_input::default(theme, status)
            });
        let input = self.idle_caret_input(input, dyn_capturing);
        // A click on the field hands the keys to it: during a command that
        // dynamic input answers (#4539), and before one, for the command
        // typed next (#5757).
        let input = crate::ui::kit::press_first(
            input,
            iced::mouse::Button::Left,
            Message::CommandLine(CommandLineMsg::Claim),
        );
        let autocomplete = self.suggestions(show_autocomplete);

        // Dropdown trigger next to the input. Clicking it pops up the
        // full backlog (everything pushed since the app started) so the
        // user can recover anything that has already faded off the
        // overlay.
        let dropdown_icon = if self.history_open {
            crate::ui::icons::themed_arrow_down(11.0)
        } else {
            crate::ui::icons::themed_arrow_right(11.0)
        };
        let dropdown_btn = button(dropdown_icon)
            .on_press(Message::CommandHistory(CommandHistoryMsg::Toggle))
            .style(button::text)
            .padding(LIST_PAD);
        let inline_overlay = (show_inline_completion && !dyn_capturing)
            .then(|| self.inline_completion())
            .flatten()
            .map(|suffix| {
                let typed_w = crate::ui::ribbon::text_width(&self.input, self.font_size, self.font);
                let suffix_pill = container(
                    text(suffix)
                        .size(self.font_size)
                        .font(self.font)
                        .shaping(iced::widget::text::Shaping::Advanced)
                        .wrapping(iced::widget::text::Wrapping::None)
                        .style(|theme: &Theme| iced::widget::text::Style {
                            color: Some(text_color(theme).scale_alpha(0.75)),
                        }),
                )
                .style(|theme: &Theme| container::Style {
                    background: Some(Background::Color(
                        crate::ui::style::chrome::accent(theme).scale_alpha(0.28),
                    )),
                    border: Border {
                        radius: 2.0.into(),
                        ..Default::default()
                    },
                    ..Default::default()
                });
                container(
                    row![Space::new().width(Length::Fixed(typed_w)), suffix_pill]
                        .align_y(iced::Center),
                )
                .width(Length::Fill)
                .height(Length::Fill)
                .align_y(iced::alignment::Vertical::Center)
                .clip(true)
                .padding(Padding {
                    top: 4.0,
                    right: 30.0,
                    bottom: 4.0,
                    left: 6.0,
                })
            });
        let mut input_layers = stack![input];
        if let Some(overlay) = inline_overlay {
            input_layers = input_layers.push(overlay);
        }
        let input_with_history = input_layers
            .push(
                container(dropdown_btn)
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .align_x(iced::alignment::Horizontal::Right)
                    .align_y(iced::alignment::Vertical::Center),
            )
            .width(Length::Fill);
        let (mcp_tooltip, mcp_color) = mcp_status(control_enabled, control_busy, pick_pending);
        let mcp_btn = button(text("MCP").size(ui_text::UI))
            .on_press(Message::Control(ControlMsg::Toggle))
            .style(move |theme: &Theme, status| {
                let mcp_color = mcp_color(theme);
                let mut style = button::subtle(theme, status);
                style.background = Some(Background::Color(mcp_color));
                style.text_color = Color::from_rgb(0.08, 0.08, 0.10);
                style.border.color = mcp_color;
                style.border.width = km::line();
                style
            })
            .padding(BUTTON_PAD);
        let mcp_btn =
            crate::ui::kit::tooltip(mcp_btn, t!(mcp_tooltip), crate::ui::kit::TipPosition::Top);
        let mcp_copy_btn = button(crate::ui::icons::themed(
            crate::ui::icons::COPY,
            km::BAR_ICON,
        ))
        .on_press(Message::Control(ControlMsg::CopySetup))
        .style(crate::ui::kit::flat_button_style(false))
        .padding([km::LINE * 2.0, km::TOOL_GAP]);
        let mcp_copy_btn = crate::ui::kit::tooltip(
            mcp_copy_btn,
            t!("Copy MCP client setup"),
            crate::ui::kit::TipPosition::Top,
        );
        let mcp_btn = container(
            row![mcp_btn, mcp_copy_btn]
                .spacing(BUTTON_GAP)
                .align_y(iced::Center),
        )
        .padding(Padding {
            top: 0.0,
            right: 6.0,
            bottom: 0.0,
            left: 0.0,
        });
        let graph_btn = button(crate::ui::icons::themed(
            crate::ui::icons::NODE_GRAPH,
            km::BAR_ICON,
        ))
        .on_press(Message::Graph(crate::ui::node_graph::GraphMsg::Toggle))
        .style(crate::ui::kit::flat_button_style(graph_open))
        .padding([km::LINE * 2.0, km::TOOL_GAP]);
        let graph_btn = crate::ui::kit::tooltip(
            graph_btn,
            t!("Node graph"),
            crate::ui::kit::TipPosition::Top,
        );
        // Enter without a keyboard (touch screens): the same as the context
        // menu's Enter.
        let enter_btn = button(crate::ui::icons::themed(
            crate::ui::icons::CHECK,
            km::BAR_ICON,
        ))
        .on_press(Message::CommandLine(CommandLineMsg::Finalize))
        .style(crate::ui::kit::flat_button_style(false))
        .padding([km::LINE * 2.0, km::TOOL_GAP]);
        let enter_btn =
            crate::ui::kit::tooltip(enter_btn, t!("Enter"), crate::ui::kit::TipPosition::Top);
        // Drag to float the command line elsewhere; double-click docks it.
        let move_grip = crate::ui::kit::tooltip(
            iced::widget::mouse_area(
                container(crate::ui::icons::themed(crate::ui::icons::MOVE, km::BAR_ICON))
                    .padding([km::LINE * 2.0, km::TOOL_GAP]),
            )
            .on_press(Message::CommandLine(CommandLineMsg::MoveGrab))
            .on_double_click(Message::CommandLine(CommandLineMsg::Dock))
            .interaction(iced::mouse::Interaction::Grab),
            t!("Drag to move; double-click to dock"),
            crate::ui::kit::TipPosition::Top,
        );
        // Drag the right edge to widen or narrow the command line; a
        // double-click puts the default width back (#4482).
        let width_grip = crate::ui::kit::tooltip(
            iced::widget::mouse_area(
                container(column![])
                    .width(Length::Fixed(6.0))
                    .height(Length::Fixed(BAR_H)),
            )
            .on_press(Message::CommandLine(CommandLineMsg::WidthGrab))
            .on_double_click(Message::CommandLine(CommandLineMsg::WidthReset))
            .interaction(iced::mouse::Interaction::ResizingHorizontally),
            t!("Drag to resize; double-click to reset"),
            crate::ui::kit::TipPosition::Top,
        );
        // The arrow folds the buttons after it away and brings them back
        // (#4486).
        let tools_hidden = self.tools_hidden;
        let tools_toggle = button(if tools_hidden {
            crate::ui::icons::themed_arrow_left(11.0)
        } else {
            crate::ui::icons::themed_arrow_right(11.0)
        })
        .on_press(Message::CommandLine(CommandLineMsg::ToolsToggle))
        .style(crate::ui::kit::flat_button_style(false))
        .padding([km::LINE * 2.0, km::TOOL_GAP]);
        let tools_toggle = crate::ui::kit::tooltip(
            tools_toggle,
            if tools_hidden {
                t!("Show tools")
            } else {
                t!("Hide tools")
            },
            crate::ui::kit::TipPosition::Top,
        );
        // Folded, the literal-space button goes too; a typed `>` or `(` still
        // turns literal spaces on (#4486).
        let mut input_row = row![move_grip].spacing(km::TOOL_GAP).align_y(iced::Center);
        if !tools_hidden {
            input_row = input_row.push(literal_btn);
        }
        let mut input_row = input_row.push(input_with_history).push(tools_toggle);
        if !tools_hidden {
            input_row = input_row.push(enter_btn).push(graph_btn).push(mcp_btn);
        }
        let input_row = input_row.push(width_grip);

        // Full backlog dropdown — appears ABOVE the input pill when open. The
        // whole log is rendered in ONE read-only `text_editor` (backed by
        // `history_content`) rather than per-line labels, so a single mouse
        // drag selects across lines and Ctrl+C copies the lot — issue #232.
        // Edits are dropped in the update handler, keeping it read-only. A
        // surrounding scrollable supplies the visible scrollbar while
        // `opaque` stops its mouse-wheel events reaching the drawing behind it.
        let dropdown: Element<'a, Message> = if self.history_open {
            let history_height = self
                .history_height
                .clamp(HISTORY_HEIGHT_MIN, history_max_height(window_height));
            let log = text_editor(history_content)
                .on_action(|v0| Message::CommandHistory(CommandHistoryMsg::Edit(v0)))
                .size(ui_text::UI)
                .padding(ROW_PAD)
                .height(Length::Shrink)
                .highlight_with::<HistoryHighlighter>(
                    self.history_highlight_settings(),
                    history_highlight_format,
                )
                .style(|theme: &Theme, _status| text_editor::Style {
                    background: Background::Color(crate::ui::style::chrome::surface(theme)),
                    border: Border::default(),
                    placeholder: crate::ui::style::readable::hint_text(theme),
                    value: crate::ui::style::chrome::text(theme),
                    selection: crate::ui::style::chrome::accent(theme).scale_alpha(0.5),
                });
            let log = scrollable(log)
                .id(iced::widget::Id::new(HISTORY_SCROLL_ID))
                .height(Length::Fixed(history_height))
                .direction(scrollable::Direction::Vertical(
                    scrollable::Scrollbar::new()
                        .width(km::SCROLL_THUMB_W + 2.0 * km::LINE)
                        .scroller_width(km::SCROLL_THUMB_W),
                ))
                .anchor_bottom();
            // Header strip: a Copy-all and a Clear button pinned above the log.
            let copy_btn = button(
                row![
                    crate::ui::icons::themed_success(crate::ui::icons::COPY, 11.0),
                    text(t!("Copy")).size(ui_text::UI),
                ]
                .spacing(km::TOOL_GAP)
                .align_y(iced::Center),
            )
            .on_press(Message::CommandHistory(CommandHistoryMsg::Copy))
            .style(header_btn_style)
            .padding(BUTTON_PAD);
            let clear_btn = button(
                row![
                    crate::ui::icons::themed_warning(crate::ui::icons::TRASH, 11.0),
                    text(t!("Clear")).size(ui_text::UI),
                ]
                .spacing(km::TOOL_GAP)
                .align_y(iced::Center),
            )
            .on_press(Message::CommandHistory(CommandHistoryMsg::Clear))
            .style(header_btn_style)
            .padding(BUTTON_PAD);
            // The object of the LIST result the caret stands in.
            let object = self.object_at_line(history_content.cursor().position.line);
            let object_btn = button(
                row![
                    crate::ui::icons::themed(crate::ui::icons::zoom_icon(), 11.0),
                    text(t!("Zoom Object")).size(ui_text::UI),
                ]
                .spacing(km::TOOL_GAP)
                .align_y(iced::Center),
            )
            .on_press_maybe(
                object.map(|o| Message::CommandHistory(CommandHistoryMsg::ShowObject(o.clone()))),
            )
            .style(header_btn_style)
            .padding(BUTTON_PAD);
            // Collapses the console back to the single input line (#1094).
            let collapse_btn = button(crate::ui::icons::themed_arrow_down(11.0))
                .on_press(Message::CommandHistory(CommandHistoryMsg::Toggle))
                .style(header_btn_style)
                .padding(BUTTON_PAD);
            let header = container(
                row![
                    Space::new().width(Length::Fill),
                    object_btn,
                    copy_btn,
                    clear_btn,
                    collapse_btn
                ]
                .spacing(ITEM_GAP)
                .align_y(iced::Center),
            )
            .width(Length::Fill)
            .padding(ROW_PAD);
            let panel = container(column![header, log])
                .width(Length::Fill)
                .padding(Padding {
                    top: 2.0,
                    right: 8.0,
                    bottom: 4.0,
                    left: 8.0,
                });
            let resize = iced::widget::mouse_area(
                container(crate::ui::icons::themed_primary(
                    crate::ui::icons::RESIZE,
                    15.0,
                ))
                .padding([0, 2]),
            )
            .on_press(Message::CommandHistory(CommandHistoryMsg::ResizeGrab))
            .on_double_click(Message::CommandHistory(CommandHistoryMsg::HeightReset))
            .interaction(iced::mouse::Interaction::ResizingVertically);
            let panel = stack![
                panel,
                container(resize)
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .align_x(iced::alignment::Horizontal::Left)
                    .align_y(iced::alignment::Vertical::Top),
            ];
            opaque(panel)
        } else {
            container(column![]).height(0).into()
        };

        // The transient recent lines and the full archive are two views of the
        // same history. Showing both while the archive is open creates a fake
        // second history region and visually disconnects the input row (#555).
        let opacity = f32::from(self.opacity_percent) / 100.0;
        let recent_history: Element<'a, Message> = if self.history_open || !has_recent_history {
            container(column![]).height(0).into()
        } else {
            iced::widget::mouse_area(
                container(history_rows)
                    .style(move |theme: &Theme| container::Style {
                        background: Some(Background::Color(
                            crate::ui::style::chrome::surface(theme).scale_alpha(opacity),
                        )),
                        ..Default::default()
                    })
                    .width(Length::Fill)
                    .padding([2.0 * km::LINE, 0.0]),
            )
            // A click on the lines is no point of the drawing under them.
            // During a command it hands the keyboard to the input, as a click
            // on the input does.
            .on_press(if dyn_capturing {
                Message::CommandLine(CommandLineMsg::Claim)
            } else {
                Message::CommandHistory(CommandHistoryMsg::Hover(true))
            })
            .on_enter(Message::CommandHistory(CommandHistoryMsg::Hover(true)))
            .on_exit(Message::CommandHistory(CommandHistoryMsg::Hover(false)))
            .into()
        };
        let history_divider: Element<'a, Message> = if self.history_open {
            rule::horizontal(1).into()
        } else {
            container(column![]).height(0).into()
        };

        let history_open = self.history_open;
        let input_row = container(input_row)
            .style(move |theme: &Theme| {
                let color =
                    crate::ui::style::chrome::surface_raised(theme).scale_alpha(opacity);
                container::Style {
                    background: Some(Background::Color(color)),
                    ..Default::default()
                }
            })
            .width(Length::Fill)
            // Match the drawing tab bar / status bar height, and vertically
            // centre the prompt/input/dropdown within it (issue #216).
            .center_y(Length::Fixed(BAR_H));
        // In the upper half of the drawing the input row stays where it was
        // dragged and the prompt lines and the console hang under it: above
        // it they had no room and covered the input row (#4902).
        let body = if history_below {
            column![input_row, history_divider, dropdown, recent_history]
        } else {
            column![autocomplete, dropdown, recent_history, history_divider, input_row]
        };
        container(body.width(Length::Fill))
            .style(move |theme: &Theme| container::Style {
                background: Some(Background::Color(
                    crate::ui::style::chrome::surface(theme).scale_alpha(opacity),
                )),
                border: Border {
                    color: crate::ui::style::chrome::border(theme),
                    width: if history_open { km::line() } else { 0.0 },
                    radius: 4.0.into(),
                },
                ..Default::default()
            })
            .width(Length::Fill.max(self.width))
            .into()
    }
}

/// Command names matching `needle`, ranked for autocomplete: case-insensitive
/// substring match (typing `LEADER` surfaces `LEADER`, `MLEADER`, `QLEADER`),
/// prefix matches first, commands before system variables (`HA` gives
/// `HATCH` before `HALOGAP`, #4695), then alphabetical, capped at
/// [`AUTOCOMPLETE_LIMIT`].
/// Shared by the suggestion popup and the Enter-key closest-match fallback so
/// both agree on the top suggestion.
///
/// Names come from `names`, the built-in command names (the application's
/// list, [`CommandLine::command_names`]), merged with `dynamic`, the command
/// names contributed by loaded plugins (runtime, so they can't be `&'static`;
/// see #272). Returns owned strings to carry both sources.
///
/// `aliases` is the `alias → command` table. Aliases themselves are dropped from
/// the results, so a terse `CC` is typeable and dispatches (via the alias table)
/// but never clutters the suggestions — only its target `COPYCLIP` is offered.
/// And when the whole input is an alias, its target command is forced to the top
/// so the highlighted suggestion matches what pressing Enter actually runs
/// (typing `AA` highlights `AREA`, `L` highlights `LINE`). (#288)
pub fn ranked_matches(
    needle: &str,
    names: &[&str],
    dynamic: &[String],
    aliases: &rustc_hash::FxHashMap<String, String>,
) -> Vec<String> {
    ranked_matches_used(needle, names, dynamic, aliases, &[])
}

/// The system variable names, uppercase, gathered once.
fn system_variable_set() -> &'static rustc_hash::FxHashSet<String> {
    static SET: std::sync::OnceLock<rustc_hash::FxHashSet<String>> = std::sync::OnceLock::new();
    SET.get_or_init(|| {
        crate::modules::registry::system_variables()
            .map(|name| name.to_ascii_uppercase())
            .collect()
    })
}

/// [`ranked_matches`], with the commands in `used` (the commands run, one
/// entry per run) ranked by how often they ran, after the prefix and the
/// command-before-variable keys.
pub fn ranked_matches_used(
    needle: &str,
    names: &[&str],
    dynamic: &[String],
    aliases: &rustc_hash::FxHashMap<String, String>,
    used: &[String],
) -> Vec<String> {
    let mut matches = ranked_all(needle, names, dynamic, aliases, used);
    matches.truncate(AUTOCOMPLETE_LIMIT);
    matches
}

/// Every command and system variable that matches `needle`, in the order
/// [`ranked_matches_used`] lists them, before the list is cut.
fn ranked_all(
    needle: &str,
    names: &[&str],
    dynamic: &[String],
    aliases: &rustc_hash::FxHashMap<String, String>,
    used: &[String],
) -> Vec<String> {
    let needle = needle.trim().to_uppercase();
    if needle.is_empty() || needle.starts_with('(') || needle.starts_with('>') {
        return Vec::new();
    }
    let mut matches: Vec<String> = names
        .iter()
        .map(|cmd| cmd.to_string())
        // Plugin names are uppercased to match the built-ins and the needle,
        // so ranking and display stay consistent across both sources.
        .chain(dynamic.iter().map(|cmd| cmd.to_uppercase()))
        .chain(crate::ui::user_commands::names())
        // Hide aliases (keys of the table); their target command still shows.
        .filter(|cmd| cmd.contains(&needle) && !aliases.contains_key(cmd))
        .collect();
    matches.sort();
    matches.dedup();
    // An exact match first, prefix matches above mid-string ones, commands above system
    // variables, the most used first, then alphabetical so the order is
    // stable as the user keeps typing.
    let variables = system_variable_set();
    let runs = |name: &str| {
        used.iter()
            .filter(|run| {
                run.split_whitespace()
                    .next()
                    .is_some_and(|verb| verb.eq_ignore_ascii_case(name))
            })
            .count()
    };
    matches.sort_by_cached_key(|name| {
        (
            // The exact name first, whatever ran more (#4714).
            *name != needle,
            !name.starts_with(&needle),
            variables.contains(name),
            std::cmp::Reverse(runs(name)),
            name.clone(),
        )
    });
    // If the entire input is an alias, its target is what Enter runs, so make it
    // the first (highlighted) suggestion — even when the target has no substring
    // overlap with the alias (`AA` → `AREA`) and so wouldn't otherwise appear.
    if let Some(target) = aliases.get(&needle) {
        matches.retain(|m| m != target);
        matches.insert(0, target.clone());
    }
    matches
}

/// Rank matching commands and system variables into two independent lists so
/// matching commands can list at the top while system variables sit in their
/// own collapsible group below (#4695).
fn ranked_commands_and_variables(
    needle: &str,
    names: &[&str],
    dynamic: &[String],
    aliases: &rustc_hash::FxHashMap<String, String>,
    used: &[String],
) -> (Vec<String>, Vec<String>) {
    let variables = system_variable_set();
    let (mut commands, mut sysvars): (Vec<String>, Vec<String>) =
        ranked_all(needle, names, dynamic, aliases, used)
            .into_iter()
            .partition(|name| !variables.contains(name));
    commands.truncate(AUTOCOMPLETE_LIMIT);
    sysvars.truncate(AUTOCOMPLETE_LIMIT);
    (commands, sysvars)
}

/// Case-insensitive prefix completion tail for `typed` against `candidate`.
fn completion_suffix<'a>(typed: &str, candidate: &'a str) -> Option<&'a str> {
    if typed.is_empty() {
        return None;
    }
    let mut typed_chars = typed.chars();
    let mut cand_indices = candidate.char_indices();
    loop {
        match (typed_chars.next(), cand_indices.next()) {
            (None, Some((byte_idx, _))) => return Some(&candidate[byte_idx..]),
            (None, None) => return None,
            (Some(_), None) => return None,
            (Some(tc), Some((_, cc))) => {
                if !tc.to_lowercase().eq(cc.to_lowercase()) {
                    return None;
                }
            }
        }
    }
}

/// A layer colour's square in a suggestion row.
fn suggestion_swatch<'a>(color: &document::types::Color) -> Element<'a, Message> {
    let swatch_color = crate::ui::window::layers::iced_color_from_acad(color);
    container(text(""))
        .style(move |theme: &Theme| container::Style {
            background: Some(Background::Color(swatch_color)),
            border: Border {
                color: crate::ui::style::chrome::border(theme),
                width: km::line(),
                radius: 1.0.into(),
            },
            ..Default::default()
        })
        .width(SWATCH)
        .height(SWATCH)
        .into()
}

/// The dimmed text after a suggestion's name: a command's summary, or the
/// kind of a drawing name.
fn suggestion_summary<'a>(
    summary: impl iced::widget::text::IntoFragment<'a>,
    is_selected: bool,
) -> Element<'a, Message> {
    text(summary)
        .size(ui_text::UI)
        .width(Length::Fill)
        .wrapping(iced::widget::text::Wrapping::WordOrGlyph)
        .style(move |theme: &Theme| {
            let base = if is_selected {
                crate::ui::style::chrome::strong(theme)
            } else {
                crate::ui::style::chrome::text(theme)
            };
            iced::widget::text::Style {
                color: Some(Color { a: 0.7, ..base }),
            }
        })
        .into()
}

/// A suggestion row: lit when highlighted, a hover colour under the pointer.
fn suggestion_row_style(theme: &Theme, status: button::Status, is_selected: bool) -> button::Style {
    let pair = if is_selected {
        iced::theme::palette::Pair::new(
            crate::ui::style::chrome::lit(theme),
            crate::ui::style::chrome::strong(theme),
        )
    } else if matches!(status, button::Status::Hovered | button::Status::Pressed) {
        iced::theme::palette::Pair::new(
            crate::ui::style::chrome::hover(theme),
            crate::ui::style::chrome::strong(theme),
        )
    } else {
        iced::theme::palette::Pair::new(
            crate::ui::style::chrome::surface(theme),
            crate::ui::style::chrome::text(theme),
        )
    };
    button::Style {
        background: Some(Background::Color(pair.color)),
        text_color: pair.text,
        border: Border::default(),
        ..Default::default()
    }
}

/// A collapsible group header row in the suggestion popup (#4695).
fn suggestion_group_header_style(
    theme: &Theme,
    status: button::Status,
    is_selected: bool,
) -> button::Style {
    let pair = if is_selected {
        iced::theme::palette::Pair::new(
            crate::ui::style::chrome::lit(theme),
            crate::ui::style::chrome::strong(theme),
        )
    } else if matches!(status, button::Status::Hovered | button::Status::Pressed) {
        iced::theme::palette::Pair::new(
            crate::ui::style::chrome::hover(theme),
            crate::ui::style::chrome::strong(theme),
        )
    } else {
        iced::theme::palette::Pair::new(
            crate::ui::style::chrome::surface_raised(theme),
            crate::ui::style::chrome::text(theme),
        )
    };
    button::Style {
        background: Some(Background::Color(pair.color)),
        text_color: pair.text,
        border: Border::default(),
        ..Default::default()
    }
}

/// The drawing names that contain `needle`, ignoring case, for the
/// suggestion popup: names that start with it first, then by kind (layers,
/// blocks, hatch patterns, views, text, dimension and visual styles) and name;
/// at most [`CONTENT_LIMIT`] per kind. An AutoLISP line (`(`...) finds none.
pub fn ranked_content<'a>(
    needle: &str,
    names: impl IntoIterator<Item = (ContentKind, &'a str, Option<document::types::Color>)>,
) -> Vec<ContentMatch> {
    let needle = needle.trim().to_uppercase();
    if needle.is_empty() || needle.starts_with('(') {
        return Vec::new();
    }
    let mut found: Vec<(bool, ContentKind, String, ContentMatch)> = names
        .into_iter()
        .filter_map(|(kind, name, color)| {
            let upper = name.to_uppercase();
            upper.contains(&needle).then(|| {
                let item = ContentMatch {
                    kind,
                    name: name.to_string(),
                    color,
                };
                (!upper.starts_with(&needle), kind, upper, item)
            })
        })
        .collect();
    found.sort_by(|a, b| (a.0, a.1, &a.2).cmp(&(b.0, b.1, &b.2)));
    let mut per_kind = [0usize; 7];
    found
        .into_iter()
        .filter(|(_, kind, _, _)| {
            let slot = match kind {
                ContentKind::Layer => 0,
                ContentKind::Block => 1,
                ContentKind::HatchPattern => 2,
                ContentKind::View => 3,
                ContentKind::TextStyle => 4,
                ContentKind::DimStyle => 5,
                ContentKind::VisualStyle => 6,
            };
            if per_kind[slot] >= CONTENT_LIMIT {
                return false;
            }
            per_kind[slot] += 1;
            true
        })
        .map(|(_, _, _, item)| item)
        .collect()
}

/// Flat button style for the history dropdown's Copy / Clear strip: a subtle
/// filled pill that brightens on hover.
fn header_btn_style(theme: &Theme, status: button::Status) -> button::Style {
    let pair = if matches!(status, button::Status::Hovered | button::Status::Pressed) {
        iced::theme::palette::Pair::new(
            crate::ui::style::chrome::hover(theme),
            crate::ui::style::chrome::strong(theme),
        )
    } else {
        iced::theme::palette::Pair::new(
            crate::ui::style::chrome::surface_raised(theme),
            crate::ui::style::chrome::text(theme),
        )
    };
    button::Style {
        background: Some(Background::Color(pair.color)),
        text_color: pair.text,
        border: Border {
            color: crate::ui::style::chrome::border(theme),
            width: km::line(),
            radius: 3.0.into(),
        },
        ..Default::default()
    }
}

/// The user's command-line text colour, packed `0x01RRGGBB`; 0 keeps the
/// theme's. Global because the history highlighter takes a plain `fn`.
static TEXT_COLOR: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub fn set_text_color(rgb: Option<[u8; 3]>) {
    let packed = rgb.map_or(0, |[r, g, b]| 1 << 24 | u32::from_be_bytes([0, r, g, b]));
    TEXT_COLOR.store(packed, std::sync::atomic::Ordering::Relaxed);
}

fn user_text_color() -> Option<Color> {
    match TEXT_COLOR.load(std::sync::atomic::Ordering::Relaxed) {
        0 => None,
        packed => {
            let [_, r, g, b] = packed.to_be_bytes();
            Some(Color::from_rgb8(r, g, b))
        }
    }
}

fn text_color(theme: &Theme) -> Color {
    user_text_color().unwrap_or(crate::ui::style::chrome::text(theme))
}

fn history_color(theme: &Theme, kind: &EntryKind) -> Color {
    let palette = theme.palette();
    match kind {
        EntryKind::Command => text_color(theme),
        EntryKind::Output | EntryKind::Table => text_color(theme).scale_alpha(0.72),
        EntryKind::Error => palette.danger.base.color,
        EntryKind::Warning => palette.warning.base.color,
        EntryKind::Info => user_text_color().unwrap_or_else(|| {
            accessible_accent_threshold(
                crate::ui::style::chrome::accent(theme),
                crate::ui::style::chrome::surface(theme),
                crate::ui::style::chrome::text(theme),
                4.5,
            )
        }),
    }
}

fn history_highlight_format(
    (kind, font): &(EntryKind, iced::Font),
    theme: &Theme,
) -> iced::advanced::text::highlighter::Format<iced::Font> {
    iced::advanced::text::highlighter::Format {
        color: Some(history_color(theme, kind)),
        font: match kind {
            EntryKind::Error | EntryKind::Warning => {
                Some(font.weight(iced::font::Weight::Bold))
            }
            EntryKind::Table => Some(iced::Font::MONOSPACE),
            _ => None,
        },
    }
}

/// The command line's display options: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum CommandLineMsg {
    /// Change how long command-line history lines stay visible (COMMANDLINEFADETIME).
    FadeChanged(i32),
    /// Change the command line's panel opacity (COMMANDLINEOPACITY).
    OpacityChanged(u8),
    /// Options › Display: the command line font family ("" = interface font).
    FontChanged(String),
    FontSizeChanged(u16),
    /// A text field captured SPACE while it is rebound away from
    /// COMMANDSPACE; run the binding only if the command input has focus.
    SpaceProbe,
    /// A text field took this chord (Ctrl+A, Ctrl+C, Ctrl+X) for its text:
    /// ask whether it was the command line.
    ChordProbe(String),
    /// It was the command line: with nothing typed there, the chord is the
    /// drawing's.
    ChordResolved(String),
    /// The command input has focus: drop the space it just typed and run the
    /// SPACE binding.
    SpaceResolved,
    /// A widget captured Up/Down; resolve it only if the command input owns
    /// keyboard focus.
    ArrowProbe {
        direction: crate::ui::messages::ArrowKey,
        extend_selection: bool,
    },
    /// Result of the command-input focus query for a captured Up/Down key.
    ArrowResolved {
        direction: crate::ui::messages::ArrowKey,
        focused: bool,
        extend_selection: bool,
    },
    /// Drag the command line by its grip (floating mode).
    MoveGrab,
    MoveMove(iced::Point),
    MoveRelease,
    /// Drag the command line's right edge to set its width.
    WidthGrab,
    WidthMove(iced::Point),
    WidthRelease,
    /// The command line back at its default width.
    WidthReset,
    /// Put a floating command line back at the bottom of the drawing area.
    Dock,
    /// SVG markup pasted into the command line: the drawing's own copy or a
    /// picture, never typed text (#2623).
    PasteMarkup,
    Submit,
    /// Append one typed character to the command-line input from the
    /// global key-press subscription. Used when the text-input widget
    /// itself isn't focused (focus parked on viewport / button / etc.)
    /// so typing still routes to the command line.
    AppendChar(String),
    /// A character key went up: ends a held Shift+letter override.
    HeldOverrideRelease,
    /// Pop the trailing character off the command-line input — backspace
    /// counterpart to `CommandAppendChar`.
    Backspace,
    /// TAB pressed: move focus to the next dynamic-input field or
    /// autocomplete suggestion.
    DynTabNext,
    /// Shift+TAB: move to the previous contextual autocomplete suggestion.
    DynTabPrev,
    /// Toggle the persistent literal-space mode (the `>` button): while on,
    /// every command line behaves as if it started with `>` — Space stays in
    /// the input instead of submitting. Saved in the user config.
    LiteralToggle,
    /// Fold the Enter, node graph and MCP buttons away, or bring them back.
    ToolsToggle,
    /// The read-only field was clicked while dynamic input held the
    /// keystrokes: the command line takes them until the command ends.
    Claim,
    /// User clicked an autocomplete suggestion — fill the input with
    /// the chosen command name and dispatch it.
    SuggestionPick(String),
    /// User clicked a drawing name in the suggestions: make the layer
    /// current, insert the block, hatch with the pattern or restore the view.
    ContentSuggestionPick(ContentMatch),
    /// User clicked a collapsible suggestion group header (#4695).
    ToggleSuggestionGroup(SuggestionGroup),
    /// User clicked a command-line option button — feed its keyword to the
    /// active command as if typed (empty keyword = Enter). (#304)
    OptionPick(String),
    /// Enter pressed globally — finalises the active command (no text-input involvement).
    Finalize,
    /// Space pressed globally — a literal space in the MText preview, otherwise
    /// finalises like Enter.
    Space,
    /// Escape pressed globally — cancels the active command.
    Escape,
}

/// The command line's history: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum CommandHistoryMsg {
    /// Recall previous command in history (↑ arrow key).
    Prev,
    /// Recall next command in history (↓ arrow key).
    Next,
    /// Toggle the dropdown listing the full command-line history.
    Toggle,
    /// Grab/move/release the expanded history panel's top resize edge.
    ResizeGrab,
    ResizeMove(iced::Point),
    ResizeRelease,
    /// Restore the expanded history panel to its default height.
    HeightReset,
    /// Copy the full command-line history (every line) to the system
    /// clipboard as plain text — issue #232, so output can be pasted for
    /// debugging instead of screenshotted.
    Copy,
    #[cfg(target_arch = "wasm32")]
    Copied(bool),
    /// Clear every line from the command-line history.
    Clear,
    /// Text-editor action from the read-only history dropdown. Only
    /// non-editing actions (cursor moves, selection, scroll) are applied so
    /// the log stays read-only while remaining drag-selectable and copyable.
    Edit(iced::widget::text_editor::Action),
    /// The same from one of the texts above the input, counted from the top.
    Recent(usize, iced::widget::text_editor::Action),
    /// The pointer entered (true) or left the command line's overlay history.
    Hover(bool),
    /// Light the object of a LIST result in the drawing, or none.
    LightObject(Option<HistoryObject>),
    /// Zoom to the object of a LIST result.
    ShowObject(HistoryObject),
}

#[cfg(test)]
mod tests {
    use super::{
        format_error, history_highlight_format, mcp_status, ranked_matches, CommandLine, EntryKind,
        ERROR_PREFIX, INFO_PREFIX,
    };
    use crate::t;
    use rustc_hash::FxHashMap;

    /// Built-in names for the autocomplete tests; the application's own list
    /// is not in this crate.
    const BUILT_IN: &[&str] = &["AREA", "L", "LINE", "LINETYPE", "LTSCALE"];

    fn aliases(pairs: &[(&str, &str)]) -> FxHashMap<String, String> {
        pairs
            .iter()
            .map(|(a, c)| (a.to_string(), c.to_string()))
            .collect()
    }


    /// A new line leaves the overlay when its fade time is up: the host is
    /// told how long that is, not asked for every frame until then.
    #[test]
    fn the_next_history_expiry_is_when_the_newest_line_fades() {
        let mut cl = CommandLine::new();
        cl.set_commandline_fade_ms(3000);
        cl.push_info("opened");
        let left = cl.next_history_expiry().expect("the line fades");
        assert!(left <= std::time::Duration::from_millis(3000), "{left:?}");
        assert!(left > std::time::Duration::from_millis(2500), "{left:?}");
    }

    /// Lines that never fade, or that have faded, leave nothing to wait for.
    #[test]
    fn no_history_expiry_without_a_fade_or_after_it() {
        let mut cl = CommandLine::new();
        cl.set_commandline_fade_ms(0);
        cl.push_info("kept");
        assert_eq!(cl.next_history_expiry(), None, "COMMANDLINEFADETIME 0 keeps the lines");
        cl.set_commandline_fade_ms(1);
        std::thread::sleep(std::time::Duration::from_millis(5));
        assert_eq!(cl.next_history_expiry(), None, "the line has faded");
        assert!(!cl.has_expiring_history());
    }

    /// The right-click menu collapses the notification lines at once (#334):
    /// they no longer take room above the command line; later lines show.
    #[test]
    fn collapsing_hides_the_notification_lines_now() {
        let mut cl = CommandLine::new();
        cl.set_commandline_fade_ms(5000);
        cl.push_info("first");
        cl.push_info("second");
        assert!(cl.overlay_lines_height() > 0.0, "the lines show");
        cl.collapse_overlay_lines();
        assert_eq!(cl.overlay_lines_height(), 0.0, "collapsed at once");
        std::thread::sleep(std::time::Duration::from_millis(2));
        cl.push_info("third");
        assert_eq!(cl.overlay_lines_height(), 18.0, "a new line shows");
    }
    /// COMMANDLINEFADETIME 0 keeps the last lines for good: the right-click
    /// menu leaves them, and new ones push the oldest out (#5808).
    #[test]
    fn lines_that_never_fade_stay_through_a_menu() {
        let mut cl = CommandLine::new();
        cl.set_cliprompt_lines(3);
        cl.set_commandline_fade_ms(0);
        assert!(cl.keeps_lines());
        for line in ["first", "second", "third", "fourth"] {
            cl.push_info(line);
        }
        cl.collapse_overlay_lines();
        assert_eq!(cl.overlay_lines_height(), 3.0 * 18.0);
        cl.set_cliprompt_lines(0);
        assert!(!cl.keeps_lines());
    }
    #[test]
    fn a_warning_is_shown_without_counting_as_a_failed_command() {
        let mut line = CommandLine::new();
        let revision = line.error_revision;
        line.push_warning("GPU unavailable");
        let last = line.history.last().expect("warning must be appended");
        assert_eq!(last.kind, super::EntryKind::Warning);
        assert!(last.text.ends_with("GPU unavailable"), "{}", last.text);
        assert_eq!(line.error_revision, revision);
        assert!(line.last_error.is_none());
    }

    #[test]
    fn keys_typed_faster_than_a_frame_are_not_dropped() {
        // A macro keyboard types "LAYISO": "L" and "A" reach the model through
        // key events, but the field still shows the empty text of the last
        // frame and publishes "Y" from it, then "YI" from its own copy.
        let mut line = CommandLine::new();
        line.rendered_input.replace(Some(String::new()));
        line.input = "LA".to_string();
        let (merged, changed) = line.merge_stale_input("Y".to_string());
        assert_eq!(merged, "LAY");
        assert!(changed);
        line.input = merged;
        let (merged, changed) = line.merge_stale_input("YI".to_string());
        assert_eq!(merged, "LAYI");
        assert!(changed);

        // Typed slowly the field has rendered the model first: nothing to merge.
        let mut line = CommandLine::new();
        line.input = "LA".to_string();
        line.rendered_input.replace(Some("LA".to_string()));
        let (merged, changed) = line.merge_stale_input("LAY".to_string());
        assert_eq!(merged, "LAY");
        assert!(!changed);
        let (merged, changed) = line.merge_stale_input("L".to_string());
        assert_eq!(merged, "L");
        assert!(!changed);

        // Input fed with no frame drawn (scripts, tests) is taken as is.
        let mut line = CommandLine::new();
        let (merged, changed) = line.merge_stale_input("12,0".to_string());
        assert_eq!((merged.as_str(), changed), ("12,0", false));
        line.input.clear();
        let (merged, changed) = line.merge_stale_input("12,10".to_string());
        assert_eq!((merged.as_str(), changed), ("12,10", false));
    }

    #[test]
    fn mcp_status_distinguishes_off_ready_and_busy() {
        assert_eq!(mcp_status(false, false, false).0, "MCP control is off");
        assert_eq!(mcp_status(true, false, false).0, "MCP control is ready");
        assert_eq!(mcp_status(true, true, false).0, "MCP is handling a request");
        // A parked pick outranks the plain busy state: the person must act.
        assert_eq!(
            mcp_status(true, true, true).0,
            "MCP is waiting for you to pick — Enter confirms, Esc cancels"
        );
    }

    #[test]
    fn dynamic_plugin_commands_surface_in_autocomplete() {
        let none = FxHashMap::default();
        // No built-in command contains the plugin prefix, so an empty pool
        // yields nothing — reproducing the #272 bug's blind autocomplete.
        assert!(ranked_matches("LS_", BUILT_IN, &[], &none).is_empty());
        // A loaded plugin's commands become typeable, case-insensitively, and
        // the prefix substring surfaces every one of them.
        let pool = vec!["LS_LABEL".to_string(), "ls_autolabel".to_string()];
        let m = ranked_matches("LS_", BUILT_IN, &pool, &none);
        assert!(m.contains(&"LS_LABEL".to_string()), "got {m:?}");
        assert!(m.contains(&"LS_AUTOLABEL".to_string()), "got {m:?}");
    }

    #[test]
    fn commands_rank_before_variables_and_by_use() {
        let none = FxHashMap::default();
        let names = &["HALOGAP", "HATCH", "HATCHEDIT", "CHAMFER"];
        // A command before a system variable, a prefix before a substring.
        let m = ranked_matches("HA", names, &[], &none);
        assert_eq!(m, ["HATCH", "HATCHEDIT", "HALOGAP", "CHAMFER"]);
        // The command run most often comes first among the commands.
        let used = ["HATCHEDIT".to_string(), "hatchedit".to_string(), "HATCH".to_string()];
        let m = super::ranked_matches_used("HA", names, &[], &none, &used);
        assert_eq!(m, ["HATCHEDIT", "HATCH", "HALOGAP", "CHAMFER"]);
    }

    #[test]
    fn lisp_commands_are_told_apart_from_built_in_ones() {
        let mut line = CommandLine::new();
        line.registered_commands.push("CS".to_string());
        assert!(line.is_lisp_command("CS"));
        assert!(line.is_lisp_command("cs"));
        assert!(!line.is_lisp_command("LINE"));
        assert!(!line.is_lisp_command("C"));
        // The badge is an SVG the icon renderer can draw.
        assert!(super::LISP_COMMAND_ICON.starts_with(b"<svg"));
    }

    #[test]
    fn builtin_commands_still_match_with_an_empty_pool() {
        let m = ranked_matches("LINE", BUILT_IN, &[], &FxHashMap::default());
        assert!(m.iter().any(|c| c == "LINE"), "got {m:?}");
    }

    #[test]
    fn submit_uppercases_only_the_command_verb() {
        let mut line = CommandLine::new();
        line.input = "open /home/u/My.dwg --PluginArg".to_string();
        assert_eq!(
            line.submit().as_deref(),
            Some("OPEN /home/u/My.dwg --PluginArg")
        );
    }

    #[test]
    fn submit_preserves_lisp_expression_verbatim_even_without_whitespace() {
        let mut line = CommandLine::new();
        line.input = r#"(princ"HelloWorld")"# .to_string();
        assert_eq!(line.submit().as_deref(), Some(r#"(princ"HelloWorld")"#));

        line.input = r#"  (princ "Mixed Case")  "#.to_string();
        assert_eq!(line.submit().as_deref(), Some(r#"(princ "Mixed Case")"#));
    }

    #[test]
    fn ranked_matches_skips_lisp_and_literal_prefixes() {
        let pool = vec!["(FUNC)".to_string(), ">CMD".to_string(), "LINE".to_string()];
        let none = FxHashMap::default();
        assert!(ranked_matches("(", &[], &pool, &none).is_empty());
        assert!(ranked_matches("(FUNC", &[], &pool, &none).is_empty());
        assert!(ranked_matches(">", &[], &pool, &none).is_empty());
        assert!(ranked_matches(">CMD", &[], &pool, &none).is_empty());
    }

    #[test]
    fn allows_literal_spaces_handles_leading_whitespace_before_paren() {
        let mut line = CommandLine::new();
        assert!(!line.allows_literal_spaces());
        line.input = "  (+ 1 2".to_string();
        assert!(line.allows_literal_spaces());
        line.input = "LINE".to_string();
        assert!(!line.allows_literal_spaces());
    }

    #[test]
    fn aliases_are_hidden_but_their_command_survives() {
        // The alias `L` is dropped from suggestions while `LINE` (its target)
        // still appears. (#288)
        let a = aliases(&[("L", "LINE")]);
        let m = ranked_matches("L", BUILT_IN, &[], &a);
        assert!(
            !m.iter().any(|c| c == "L"),
            "alias L should be hidden: {m:?}"
        );
        assert!(m.iter().any(|c| c == "LINE"), "LINE should remain: {m:?}");
    }

    #[test]
    fn exact_alias_forces_its_target_to_the_top() {
        // Typing a full alias highlights the command Enter will run, even when
        // the target shares no substring with the alias (`AA` → `AREA`). (#288)
        let a = aliases(&[("AA", "AREA"), ("L", "LINE")]);
        let m = ranked_matches("AA", BUILT_IN, &[], &a);
        assert_eq!(m.first().map(String::as_str), Some("AREA"), "got {m:?}");
        let m = ranked_matches("L", BUILT_IN, &[], &a);
        assert_eq!(m.first().map(String::as_str), Some("LINE"), "got {m:?}");
    }

    #[test]
    fn preselected_alias_target_is_returned_without_navigation() {
        // With the `LT` → `LINETYPE` alias, the forced top entry is `LINETYPE`
        // and Enter must run it without requiring arrow-key navigation.
        let mut line = CommandLine::new();
        line.clear_history();
        line.command_aliases = aliases(&[("LT", "LINETYPE"), ("LTS", "LTSCALE")]);
        line.input = "LT".to_string();
        line.autocomplete_cursor = None;
        assert_eq!(
            line.selected_suggestion().as_deref(),
            Some("LINETYPE"),
            "got {:?}",
            line.autocomplete_matches()
        );
    }

    #[test]
    fn arrows_write_the_highlighted_command_into_the_input() {
        let mut line = CommandLine::new().with_command_names(&["LINE", "LINETYPE", "LIST"]);
        line.clear_history();
        line.input = "LIN".to_string();
        let list = line.autocomplete_matches();
        assert!(list.len() > 1, "got {list:?}");
        assert!(line.autocomplete_next());
        assert_eq!(line.input, list[1]);
        assert_eq!(line.autocomplete_matches(), list, "the list stays the typed one");
        assert_eq!(line.selected_suggestion().as_deref(), Some(list[1].as_str()));
        assert!(line.autocomplete_prev());
        assert_eq!(line.input, list[0]);
    }

    #[test]
    fn no_preselection_without_matches_or_input() {
        let mut line = CommandLine::new();
        line.clear_history();
        line.input = String::new();
        line.autocomplete_cursor = None;
        assert_eq!(line.selected_suggestion(), None);
        line.input = "ZZZ_NO_SUCH_COMMAND".to_string();
        assert_eq!(line.selected_suggestion(), None);
    }

    #[test]
    fn history_markers_and_copy_text_are_clean() {
        let mut line = CommandLine::new();
        line.clear_history();
        let command = "LINE";
        let info = "Object selected.";
        let error = "Unable to save: file is in use.";
        let output = "12.5, 7.0\nraw output";

        line.push_command(command);
        line.push_info(info);
        line.push_error(error);
        line.push_output(output);

        let expected = vec![
            format!("❯ {} {command}", t!("Command:")),
            format!("{INFO_PREFIX}{info}"),
            format!("{ERROR_PREFIX}{}: {error}", t!("Invalid").to_uppercase()),
            output.to_string(),
        ];
        let actual = line
            .history
            .iter()
            .map(|entry| entry.text.as_str())
            .collect::<Vec<_>>();
        assert_eq!(
            actual,
            expected.iter().map(String::as_str).collect::<Vec<_>>()
        );
        assert_eq!(
            line.history
                .iter()
                .map(|entry| entry.kind.clone())
                .collect::<Vec<_>>(),
            vec![
                EntryKind::Command,
                EntryKind::Info,
                EntryKind::Error,
                EntryKind::Output,
            ]
        );

        let plain = line.history_plain_text();
        assert!(!plain.contains('*'));
        assert_eq!(plain, expected.join("\n"));
        assert_eq!(line.history[3].text.as_bytes(), output.as_bytes());
    }

    #[test]
    fn error_and_warning_history_use_bold_highlight_format() {
        let theme = iced::Theme::Light;
        let bold = iced::Font::DEFAULT.weight(iced::font::Weight::Bold);
        for kind in [EntryKind::Error, EntryKind::Warning] {
            assert_eq!(history_highlight_format(&(kind, iced::Font::DEFAULT), &theme).font, Some(bold));
        }
        assert_eq!(
            history_highlight_format(&(EntryKind::Warning, iced::Font::DEFAULT), &theme).color,
            Some(theme.palette().warning.base.color)
        );
        for kind in [EntryKind::Command, EntryKind::Info, EntryKind::Output] {
            assert_eq!(history_highlight_format(&(kind, iced::Font::DEFAULT), &theme).font, None);
        }
    }

    #[test]
    fn issue_498_repeated_save_error_is_not_duplicated() {
        let mut line = CommandLine::new();
        let initial_len = line.history.len();
        let message = t!("Unable to save: file is in use.");
        let expected_error = format_error(message.as_ref());
        line.push_error_once(message.as_ref());
        line.push_error_once(message.as_ref());
        assert_eq!(line.history.len(), initial_len + 1);
        assert_eq!(
            line.history.last().map(|entry| entry.text.as_str()),
            Some(expected_error.as_str())
        );
        assert!(!line.history_plain_text().contains('*'));
    }

    #[test]
    fn command_recall_walks_both_directions_and_restores_the_draft() {
        let mut line = CommandLine::new();
        for command in ["LINE", "LINE", "CIRCLE"] {
            line.record_recent(command);
        }
        line.input = "PARTIAL".to_string();

        line.history_prev();
        assert_eq!(line.input, "CIRCLE");
        line.history_prev();
        assert_eq!(line.input, "LINE");
        line.history_prev();
        assert_eq!(line.input, "LINE");
        line.history_next();
        assert_eq!(line.input, "CIRCLE");
        line.history_next();
        assert_eq!(line.input, "PARTIAL");
        assert_eq!(
            line.cmd_recall,
            vec!["LINE".to_string(), "CIRCLE".to_string()]
        );
    }

    #[test]
    fn recalled_command_can_be_edited_before_submit() {
        let mut line = CommandLine::new();
        line.record_recent("MOVE");
        line.history_prev();
        line.input.push_str(" 0,0 10,0");
        let submitted = line.submit().expect("edited command");
        assert_eq!(submitted, "MOVE 0,0 10,0");
        line.record_recent(&submitted);
        assert_eq!(
            line.cmd_recall.last().map(String::as_str),
            Some("MOVE 0,0 10,0")
        );
    }

    #[test]
    fn commandline_fade_zero_never_fades() {
        let mut line = CommandLine::new();
        line.push_info("transient");
        assert!(line.has_visible_history());
        assert!(line.has_expiring_history());
        line.set_commandline_fade_ms(0);
        // At 0, entries never fade so history stays visible, but no timer tick is needed.
        assert!(line.has_visible_history());
        assert_eq!(line.visible_history_count(), 3);
        assert!(!line.has_expiring_history());
        // Pinned step prompt still shows at 0.
        line.set_step_prompt(Some("Specify point:".to_string()));
        assert!(line.has_visible_history());
        assert!(!line.has_expiring_history());
    }

    #[test]
    fn set_step_prompt_reuses_push_info_entry() {
        let mut line = CommandLine::new();
        let initial_len = line.history.len();
        line.push_info("Specify first point:");
        assert_eq!(line.history.len(), initial_len + 1);
        line.set_step_prompt(Some("Specify first point:".to_string()));
        assert_eq!(
            line.history.len(),
            initial_len + 1,
            "prompt must reuse push_info entry without duplicating"
        );
        let last = line.history.last().unwrap();
        assert!(last.pinned);
        assert_eq!(last.text, "ⓘ Specify first point:");
    }

    fn names(found: &[super::ContentMatch]) -> Vec<(super::ContentKind, &str)> {
        found
            .iter()
            .map(|item| (item.kind, item.name.as_str()))
            .collect()
    }

    #[test]
    fn drawing_names_that_start_with_the_text_rank_first_then_by_kind() {
        use super::ContentKind::{Block, HatchPattern, Layer, View};
        let found = super::ranked_content(
            "door",
            [
                (View, "Front door", None),
                (Block, "DOOR-36", None),
                (Layer, "A-DOOR", None),
                (Layer, "Doors", None),
                (HatchPattern, "ANSI31", None),
            ],
        );
        assert_eq!(
            names(&found),
            [
                (Layer, "Doors"),
                (Block, "DOOR-36"),
                (Layer, "A-DOOR"),
                (View, "Front door"),
            ]
        );
    }

    #[test]
    fn at_most_four_drawing_names_and_none_for_lisp_or_no_text() {
        use super::ContentKind::Layer;
        let many = ["A1", "A2", "A3", "A4", "A5"].map(|name| (Layer, name, None));
        assert_eq!(super::ranked_content("a", many).len(), 4);
        assert!(super::ranked_content("(a", many).is_empty());
        assert!(super::ranked_content("  ", many).is_empty());
    }

    fn line_with_content(input: &str) -> CommandLine {
        let mut line = CommandLine::new().with_command_names(BUILT_IN);
        line.clear_history();
        line.command_aliases = FxHashMap::default();
        line.input = input.to_string();
        let found =
            super::ranked_content(input, [(super::ContentKind::Layer, "LTGRAY walls", None)]);
        line.set_content_matches(input, found);
        line
    }

    #[test]
    fn the_highlight_moves_from_the_commands_onto_the_drawing_names() {
        // `LTGRAY` is no command, so the Layers group auto-expands and its
        // item is pre-selected: Enter takes it.
        let line = line_with_content("LTGRAY");
        assert_eq!(line.selected_suggestion(), None);
        assert_eq!(
            line.selected_content().map(|item| item.name),
            Some("LTGRAY walls".to_string())
        );

        // `LT` matches commands: the first command keeps the highlight, and
        // the arrow keys reach the collapsed Layers header after the last
        // command, expand it to reach the layer, and wrap back to row 0.
        let mut line = line_with_content("LT");
        let commands = line.autocomplete_matches().len();
        assert!(commands > 0);
        assert!(line.selected_content().is_none());
        assert!(line.selected_suggestion().is_some());
        for _ in 0..commands {
            line.autocomplete_next();
        }
        assert_eq!(
            line.selected_group_header(),
            Some(super::SuggestionGroup::Layer)
        );
        line.toggle_suggestion_group(super::SuggestionGroup::Layer, true);
        assert_eq!(line.selected_suggestion(), None);
        assert!(line.selected_content().is_some());
        line.autocomplete_next();
        assert_eq!(line.autocomplete_cursor, Some(0));
        line.autocomplete_prev();
        assert!(line.selected_content().is_some());
    }

    #[test]
    fn inline_completion_handles_prefixes_aliases_variables_and_content() {
        let mut line = CommandLine::new().with_command_names(&["AREA", "HATCH", "HATCHEDIT", "HALOGAP", "LIST"]);
        line.clear_history();
        line.command_aliases = aliases(&[("AA", "AREA"), ("H", "HATCH"), ("LI", "LIST")]);

        // Prefix match completes the tail.
        line.input = "ha".to_string();
        assert_eq!(line.inline_completion().as_deref(), Some("TCH"));

        // Prefix alias completes its target.
        line.input = "h".to_string();
        assert_eq!(line.inline_completion().as_deref(), Some("ATCH"));
        line.input = "li".to_string();
        assert_eq!(line.inline_completion().as_deref(), Some("ST"));

        // Non-prefix exact alias shows `(TARGET)`.
        line.input = "aa".to_string();
        assert_eq!(line.inline_completion().as_deref(), Some(" (AREA)"));

        // Exact match needs no inline suffix.
        line.input = "HATCH".to_string();
        assert_eq!(line.inline_completion(), None);

        // System-variable-only prefix auto-expands and completes inline.
        line.input = "halog".to_string();
        assert_eq!(line.inline_completion().as_deref(), Some("AP"));

        // Content-only prefix auto-expands and completes inline.
        line.input = "ansi".to_string();
        line.set_content_matches(
            "ansi",
            vec![super::ContentMatch {
                kind: super::ContentKind::HatchPattern,
                name: "ANSI31".to_string(),
                color: None,
            }],
        );
        assert_eq!(line.inline_completion().as_deref(), Some("31"));

        // Mid-string match does not fabricate a prefix suffix.
        line.content_matches.clear();
        line.input = "EDIT".to_string();
        assert_eq!(line.inline_completion(), None);

        // AUTOCOMPLETEMODE off disables inline completion.
        line.input = "ha".to_string();
        line.set_suggest_commands(false);
        assert_eq!(line.inline_completion(), None);
    }

    #[test]
    fn arrow_navigation_writes_highlighted_item_into_input_without_losing_query() {
        let mut line = CommandLine::new().with_command_names(&["HALOGAP", "HATCH", "HATCHEDIT"]);
        line.clear_history();
        line.command_aliases = FxHashMap::default();
        line.input = "ha".to_string();

        // First Down arrow moves from preselected `HATCH` to `HATCHEDIT` and writes it to `input`.
        assert!(line.autocomplete_next());
        assert_eq!(line.input, "HATCHEDIT");
        assert_eq!(line.active_autocomplete_query(), "ha");
        assert_eq!(line.inline_completion(), None);
        assert_eq!(line.autocomplete_matches(), ["HATCH", "HATCHEDIT"]);

        // Moving onto the collapsed System Variables header restores the typed query `ha`.
        assert!(line.autocomplete_next());
        assert_eq!(
            line.selected_group_header(),
            Some(super::SuggestionGroup::SystemVariable)
        );
        assert_eq!(line.input, "ha");

        // Expanding the header highlights `HALOGAP` and writes it into `input`.
        line.toggle_suggestion_group(super::SuggestionGroup::SystemVariable, true);
        assert_eq!(line.selected_suggestion().as_deref(), Some("HALOGAP"));
        assert_eq!(line.input, "HALOGAP");

        // Up arrow walks back to `HATCHEDIT` (via header) and `HATCH`.
        assert!(line.autocomplete_prev());
        assert_eq!(
            line.selected_group_header(),
            Some(super::SuggestionGroup::SystemVariable)
        );
        assert!(line.autocomplete_prev());
        assert_eq!(line.input, "HATCHEDIT");
        assert!(line.autocomplete_prev());
        assert_eq!(line.input, "HATCH");
    }

    #[test]
    fn system_variables_and_content_are_grouped_and_capped_per_kind() {
        use super::ContentKind::{HatchPattern, VisualStyle};
        use super::SuggestionGroup;

        let mut line = CommandLine::new().with_command_names(&["HALOGAP", "HATCH", "HATCHEDIT"]);
        line.clear_history();
        line.command_aliases = FxHashMap::default();
        line.input = "ha".to_string();
        let content = super::ranked_content(
            "ha",
            [
                (HatchPattern, "HA_PAT1", None),
                (HatchPattern, "HA_PAT2", None),
                (HatchPattern, "HA_PAT3", None),
                (HatchPattern, "HA_PAT4", None),
                (HatchPattern, "HA_PAT5", None),
                (VisualStyle, "Shaded (HA)", None),
            ],
        );
        // 4 HatchPatterns + 1 VisualStyle: per-kind cap keeps VisualStyle visible.
        assert_eq!(content.len(), 5);
        line.set_content_matches("ha", content);

        // Commands are flat; sysvars and content are collapsed while commands match.
        assert_eq!(line.autocomplete_matches(), ["HATCH", "HATCHEDIT"]);
        assert_eq!(line.selected_suggestion().as_deref(), Some("HATCH"));

        // Expanding SystemVariable surfaces HALOGAP in autocomplete_matches.
        line.toggle_suggestion_group(SuggestionGroup::SystemVariable, false);
        assert_eq!(
            line.autocomplete_matches(),
            ["HATCH", "HATCHEDIT", "HALOGAP"]
        );

        // Collapsing it hides HALOGAP again.
        line.toggle_suggestion_group(SuggestionGroup::SystemVariable, false);
        assert_eq!(line.autocomplete_matches(), ["HATCH", "HATCHEDIT"]);

        // Query with no matching commands auto-expands the first non-empty group.
        line.reset_autocomplete();
        line.input = "halog".to_string();
        assert_eq!(line.autocomplete_matches(), ["HALOGAP"]);
        assert_eq!(line.selected_suggestion().as_deref(), Some("HALOGAP"));
    }

    #[test]
    fn kinds_left_out_are_not_in_the_list() {
        use super::{SuggestionGroup, COMMANDS_BIT};
        let mut line = CommandLine::new().with_command_names(&["HALOGAP", "HATCH", "HATCHEDIT"]);
        line.clear_history();
        line.command_aliases = FxHashMap::default();
        line.input = "ha".to_string();
        let layers = super::ranked_content("ha", [(super::ContentKind::Layer, "HALL", None)]);
        line.set_content_matches("ha", layers);
        let headers = |line: &CommandLine| -> Vec<SuggestionGroup> {
            line.popup_rows()
                .iter()
                .filter_map(|row| match row {
                    super::PopupRow::GroupHeader { group, .. } => Some(*group),
                    _ => None,
                })
                .collect()
        };
        assert_eq!(headers(&line), [SuggestionGroup::SystemVariable, SuggestionGroup::Layer]);

        line.set_hidden_kinds(SuggestionGroup::SystemVariable.bit());
        assert_eq!(headers(&line), [SuggestionGroup::Layer]);
        assert_eq!(line.autocomplete_matches(), ["HATCH", "HATCHEDIT"]);

        // Without the commands Enter takes no other kind of row unasked.
        line.set_hidden_kinds(COMMANDS_BIT);
        assert!(line.autocomplete_matches().is_empty());
        assert_eq!(headers(&line).len(), 2);
        assert!(line.selected_suggestion().is_none() && line.selected_content().is_none());
    }

    #[test]
    fn each_kind_of_drawing_name_has_the_icon_of_its_command() {
        use super::ContentKind::*;
        for kind in [
            Layer,
            Block,
            HatchPattern,
            View,
            TextStyle,
            DimStyle,
            VisualStyle,
        ] {
            assert!(
                crate::ui::command_table::command_icon(kind.icon_command()).is_some(),
                "{kind:?}"
            );
        }
    }

    #[test]
    fn drawing_names_found_for_other_text_are_not_shown() {
        let mut line = line_with_content("LTGRAY");
        line.input = "LTGRAYX".to_string();
        assert!(line.content_rows().is_empty());
        assert!(line.selected_content().is_none());
    }
}

#[cfg(test)]
mod svg_paste_tests {
    #[test]
    fn copied_svg_is_markup_and_commands_are_not() {
        assert!(super::is_svg_markup(
            r#"<?xml version="1.0"?><svg xmlns="http://www.w3.org/2000/svg"></svg>"#
        ));
        assert!(!super::is_svg_markup("LINE"));
        assert!(!super::is_svg_markup("TEXT <value>"));
    }
}
