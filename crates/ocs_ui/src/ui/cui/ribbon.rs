//! The user's own ribbon panels and tabs, as the customization file holds
//! them. The panels and tabs that come with OCS are built in code and are
//! not described here.
//!
//! ```xml
//! <RibbonPanelSource UID="my-draw" Text="My Draw" KeyTip="M" OcsLauncher="DSETTINGS">
//!   <Name>My Draw</Name>
//!   <RibbonRow>
//!     <RibbonCommandButton MenuMacroID="circle" ButtonStyle="LargeWithText"/>
//!     <RibbonRowPanel>
//!       <RibbonRow><RibbonCommandButton MenuMacroID="arc" ButtonStyle="SmallWithText"/></RibbonRow>
//!     </RibbonRowPanel>
//!     <RibbonSplitButton ButtonStyle="SmallWithText" Behavior="SplitFollowStaticText" Text="Line">
//!       <RibbonCommandButton MenuMacroID="line"/><RibbonSeparator SeparatorStyle="Line"/><RibbonCommandButton MenuMacroID="pline"/>
//!     </RibbonSplitButton>
//!     <RibbonControl Id="LayerControl"/>
//!   </RibbonRow>
//!   <RibbonPanelBreak/>
//!   <RibbonRow>…the slideout…</RibbonRow>
//! </RibbonPanelSource>
//! <RibbonTabSource UID="rtMyTools" Text="My Tools" KeyTip="MT">
//!   <Name>My Tools</Name>
//!   <RibbonPanelSourceReference PanelId="my-draw"/>
//! </RibbonTabSource>
//! ```

use super::{ControlKind, Tool};

/// The alias of the tab that comes with OCS for the user's own panels.
pub const MY_TOOLS: &str = "rtMyTools";

/// How a panel button shows: its size, and whether and where its text is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonStyle {
    /// Full ribbon height, the text below the picture.
    #[default]
    LargeVertical,
    /// One row high with a large picture, the text beside it.
    LargeHorizontal,
    SmallWithText,
    SmallWithoutText,
    /// Full ribbon height, the picture alone.
    LargeWithoutText,
}

impl ButtonStyle {
    pub const ALL: [ButtonStyle; 5] = [
        ButtonStyle::LargeVertical,
        ButtonStyle::LargeHorizontal,
        ButtonStyle::SmallWithText,
        ButtonStyle::SmallWithoutText,
        ButtonStyle::LargeWithoutText,
    ];

    /// The name customization files give the style.
    pub fn key(self) -> &'static str {
        match self {
            ButtonStyle::LargeVertical => "LargeWithText",
            ButtonStyle::LargeHorizontal => "LargeWithHorizontalText",
            ButtonStyle::SmallWithText => "SmallWithText",
            ButtonStyle::SmallWithoutText => "SmallWithoutText",
            ButtonStyle::LargeWithoutText => "LargeWithoutText",
        }
    }

    /// The style named `key`; the names an earlier version of this branch
    /// wrote are read too.
    pub fn from_key(key: &str) -> Option<ButtonStyle> {
        let key = key.trim();
        let old = match key {
            "large-text" => Some(ButtonStyle::LargeVertical),
            "large-text-horizontal" => Some(ButtonStyle::LargeHorizontal),
            "small-text" => Some(ButtonStyle::SmallWithText),
            "small" => Some(ButtonStyle::SmallWithoutText),
            "large" => Some(ButtonStyle::LargeWithoutText),
            _ => None,
        };
        old.or_else(|| {
            Self::ALL
                .into_iter()
                .find(|style| style.key().eq_ignore_ascii_case(key))
        })
    }

    /// Whether the button takes the panel's full height.
    pub fn is_large(self) -> bool {
        matches!(
            self,
            ButtonStyle::LargeVertical | ButtonStyle::LargeWithoutText
        )
    }
}

/// A moment some tabs show for, on top of the others.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ContextRule {
    /// Multiline text is being edited.
    TextEdit,
    /// Table cells are picked.
    TableCell,
    /// A block is open in the block editor.
    BlockEdit,
    /// A hatch is made or edited.
    HatchEdit,
    /// POWERDIM runs.
    PowerDim,
    /// Only raster images are selected.
    ImageSelect,
    /// A layout is current.
    LayoutOpen,
    /// A rule OCS does not know, as the file names it: kept, never shown.
    Other(String),
}

impl ContextRule {
    pub const KNOWN: [ContextRule; 7] = [
        ContextRule::TextEdit,
        ContextRule::TableCell,
        ContextRule::BlockEdit,
        ContextRule::HatchEdit,
        ContextRule::PowerDim,
        ContextRule::ImageSelect,
        ContextRule::LayoutOpen,
    ];

    /// The name the customization files give the rule.
    pub fn key(&self) -> &str {
        match self {
            ContextRule::TextEdit => "OnTextEdit",
            ContextRule::TableCell => "OnTableCell",
            ContextRule::BlockEdit => "OnBlockEdit",
            ContextRule::HatchEdit => "OnHatchEdit",
            ContextRule::PowerDim => "OnPowerDim",
            ContextRule::ImageSelect => "OnImageSelect",
            ContextRule::LayoutOpen => "OnLayout",
            ContextRule::Other(name) => name,
        }
    }

    /// The rule's name in Customize.
    pub fn label(&self) -> String {
        match self {
            ContextRule::TextEdit => crate::tr!("cui", "state-text-edit"),
            ContextRule::TableCell => crate::tr!("cui", "state-table-cell"),
            ContextRule::BlockEdit => crate::tr!("cui", "state-block-edit"),
            ContextRule::HatchEdit => crate::tr!("cui", "state-hatch-edit"),
            ContextRule::PowerDim => crate::tr!("cui", "state-power-dim"),
            ContextRule::ImageSelect => crate::tr!("cui", "state-image-select"),
            ContextRule::LayoutOpen => crate::tr!("cui", "state-layout"),
            ContextRule::Other(name) => name.clone(),
        }
    }

    pub fn from_key(key: &str) -> ContextRule {
        let key = key.trim();
        Self::KNOWN
            .into_iter()
            .find(|rule| rule.key().eq_ignore_ascii_case(key))
            .unwrap_or_else(|| ContextRule::Other(key.to_string()))
    }
}

/// The tabs shown while `rule` holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TabRule {
    pub rule: ContextRule,
    /// Tab aliases, in order.
    pub tabs: Vec<String>,
}

impl super::CuiFile {
    /// The tabs shown while `rule` holds, if the file says.
    pub fn tab_rule(&self, rule: &ContextRule) -> Option<&TabRule> {
        self.tab_rules.iter().find(|r| r.rule == *rule)
    }
}

/// What a split button's face does after a tool is picked from its list.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SplitBehavior {
    /// The face becomes the tool picked: its picture and its name.
    Follow,
    /// The face runs and shows the tool picked, keeping the split button's
    /// own text (Circle ▾).
    #[default]
    FollowStaticText,
    /// The face stays the first tool.
    NoFollow,
    /// The whole button opens the list, and looks the same after a pick.
    DropDown,
    /// The whole button opens the list; a large one takes the name of the
    /// tool picked.
    DropDownFollow,
}

impl SplitBehavior {
    pub const ALL: [SplitBehavior; 5] = [
        SplitBehavior::Follow,
        SplitBehavior::FollowStaticText,
        SplitBehavior::NoFollow,
        SplitBehavior::DropDown,
        SplitBehavior::DropDownFollow,
    ];

    /// The name the customization files give the behaviour.
    pub fn key(self) -> &'static str {
        match self {
            SplitBehavior::Follow => "SplitFollow",
            SplitBehavior::FollowStaticText => "SplitFollowStaticText",
            SplitBehavior::NoFollow => "SplitNoFollow",
            SplitBehavior::DropDown => "DropDownNoFollow",
            SplitBehavior::DropDownFollow => "DropDownFollow",
        }
    }

    /// Whether the whole button opens the list, instead of its face
    /// running a tool.
    pub fn opens_list(self) -> bool {
        matches!(
            self,
            SplitBehavior::DropDown | SplitBehavior::DropDownFollow
        )
    }

    /// Whether the face shows the tool picked from the list.
    pub fn follows(self) -> bool {
        !matches!(self, SplitBehavior::NoFollow | SplitBehavior::DropDown)
    }

    /// Whether a large face takes the name of the tool picked.
    pub fn names_pick(self) -> bool {
        matches!(self, SplitBehavior::Follow | SplitBehavior::DropDownFollow)
    }

    pub fn from_key(key: &str) -> Option<SplitBehavior> {
        Self::ALL
            .into_iter()
            .find(|behavior| behavior.key().eq_ignore_ascii_case(key.trim()))
    }
}

/// A split button: its face runs a command, its arrow lists the others.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SplitDef {
    /// Stable across edits: the key of the last tool picked from it.
    pub id: String,
    /// Its own text, which the face shows with `FollowStaticText`.
    pub title: String,
    pub tools: Vec<Tool>,
    /// The tools a separator line goes before, by index.
    pub breaks: Vec<usize>,
    pub style: ButtonStyle,
    pub behavior: SplitBehavior,
    /// Its own picture, when the face keeps one rather than a tool's.
    pub image: Option<super::Image>,
    /// The command line the face starts with; empty: its first tool's.
    pub default: String,
    /// Its key tip on the ribbon; empty: one made from its text.
    pub keytip: String,
}

/// A line of a split button's list: a tool, or a separator.
#[derive(Clone, Debug, PartialEq)]
pub enum SplitEntry {
    Tool(Box<Tool>),
    Separator,
}

impl SplitDef {
    /// Its list in order: the tools, with the separators between them.
    pub fn entries(&self) -> Vec<SplitEntry> {
        let mut out = Vec::new();
        for (index, tool) in self.tools.iter().enumerate() {
            if self.breaks.contains(&index) {
                out.push(SplitEntry::Separator);
            }
            out.push(SplitEntry::Tool(Box::new(tool.clone())));
        }
        if self.breaks.contains(&self.tools.len()) {
            out.push(SplitEntry::Separator);
        }
        out
    }

    /// Set its list from `entries`.
    pub fn set_entries(&mut self, entries: Vec<SplitEntry>) {
        self.tools.clear();
        self.breaks.clear();
        for entry in entries {
            match entry {
                SplitEntry::Tool(tool) => self.tools.push(*tool),
                SplitEntry::Separator => {
                    if !self.breaks.contains(&self.tools.len()) {
                        self.breaks.push(self.tools.len());
                    }
                }
            }
        }
    }

    /// Change its list with `change`; what `change` answers.
    pub fn with_entries<T>(&mut self, change: impl FnOnce(&mut Vec<SplitEntry>) -> T) -> T {
        let mut entries = self.entries();
        let out = change(&mut entries);
        self.set_entries(entries);
        out
    }
}

/// One thing in a panel row.
#[derive(Clone, Debug, PartialEq)]
pub enum PanelItem {
    Button {
        tool: Tool,
        style: ButtonStyle,
    },
    Split(SplitDef),
    /// A list, box or switch, and the key tip that reaches it.
    Control {
        kind: ControlKind,
        keytip: String,
        /// The key tip of the part a style list draws beside it: the layer
        /// list of the dimension and multileader styles, the text height
        /// box of the text styles.
        part_keytip: String,
        /// How wide the list may be (`MinWidth` / `MaxWidth`).
        width: ControlWidth,
    },
    /// Rows stacked inside the row.
    SubPanel(SubRows),
    /// A line between the items of a row.
    Separator,
    /// A gap between the items of a row (`SeparatorStyle="Spacer"`).
    Spacer,
    /// An element of the file OCS does not know, as its source text: shown
    /// as nothing and written back where it was.
    Kept(String),
}

impl PanelItem {
    /// A sub-panel of `rows`, at the top of the panel's height.
    pub fn sub(rows: Vec<PanelRow>) -> Self {
        PanelItem::SubPanel(rows.into())
    }

    /// Control `kind` with no key tip.
    pub fn control(kind: ControlKind) -> Self {
        PanelItem::Control {
            kind,
            keytip: String::new(),
            part_keytip: String::new(),
            width: ControlWidth::default(),
        }
    }
}

/// How wide a list on a ribbon panel may be, in pixels: none set takes
/// the list's own width.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ControlWidth {
    pub min: Option<u16>,
    pub max: Option<u16>,
}

impl ControlWidth {
    /// `default` raised to the least width and lowered to the most.
    pub fn clamp(self, default: f32) -> f32 {
        let mut width = default;
        if let Some(min) = self.min {
            width = width.max(f32::from(min));
        }
        if let Some(max) = self.max {
            width = width.min(f32::from(max));
        }
        width
    }
}

/// The rows of a sub-panel, and whether they sit at the top of the
/// panel's height (`TopJustify`; off centres them).
#[derive(Clone, Debug, PartialEq)]
pub struct SubRows {
    pub rows: Vec<PanelRow>,
    pub top_justify: bool,
}

impl Default for SubRows {
    fn default() -> Self {
        Self {
            rows: Vec::new(),
            top_justify: true,
        }
    }
}

impl From<Vec<PanelRow>> for SubRows {
    fn from(rows: Vec<PanelRow>) -> Self {
        Self {
            rows,
            ..Self::default()
        }
    }
}

impl std::ops::Deref for SubRows {
    type Target = Vec<PanelRow>;
    fn deref(&self) -> &Vec<PanelRow> {
        &self.rows
    }
}

impl std::ops::DerefMut for SubRows {
    fn deref_mut(&mut self) -> &mut Vec<PanelRow> {
        &mut self.rows
    }
}

impl<'a> IntoIterator for &'a SubRows {
    type Item = &'a PanelRow;
    type IntoIter = std::slice::Iter<'a, PanelRow>;
    fn into_iter(self) -> Self::IntoIter {
        self.rows.iter()
    }
}

impl<'a> IntoIterator for &'a mut SubRows {
    type Item = &'a mut PanelRow;
    type IntoIter = std::slice::IterMut<'a, PanelRow>;
    fn into_iter(self) -> Self::IntoIter {
        self.rows.iter_mut()
    }
}

/// Every item of `rows`, depth first: a sub-panel gives its own items in
/// its place (the sub-panel itself is not one of them).
pub fn items_deep<'a>(rows: &'a [PanelRow]) -> Box<dyn Iterator<Item = &'a PanelItem> + 'a> {
    Box::new(rows.iter().flat_map(|row| &row.items).flat_map(
        |item| -> Box<dyn Iterator<Item = &'a PanelItem> + 'a> {
            match item {
                PanelItem::SubPanel(rows) => items_deep(rows),
                item => Box::new(std::iter::once(item)),
            }
        },
    ))
}

/// A row of a panel or of a sub-panel.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PanelRow {
    pub items: Vec<PanelItem>,
    /// A slide-out row's heading, shown when the slide-out has several.
    pub title: String,
}

/// A panel of the user's.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RibbonPanelDef {
    pub alias: String,
    /// Its label: the text on the ribbon (`Text` in the file).
    pub title: String,
    /// Its title in the Customize tree (`<Name>`); empty: the label.
    pub tree_name: String,
    /// The command the ↘ in the title strip runs.
    pub launcher: Option<String>,
    pub keytip: String,
    pub rows: Vec<PanelRow>,
    /// The first row in the slideout, shown only when the panel is open;
    /// `None` when every row is always shown.
    pub slideout_from: Option<usize>,
    /// What the launcher's tooltip calls its dialog.
    pub launcher_label: String,
    /// The launcher's KeyTip anchor; empty: one made from the alias.
    pub launcher_anchor: String,
    /// The launcher's own key tip.
    pub launcher_keytip: String,
    /// The slide-out's id, which pins and key tips go by; empty: one made
    /// from the alias.
    pub slide_id: String,
    pub extra: Vec<String>,
    /// A panel of the main file the user's file takes out.
    pub deleted: bool,
}

/// `name` when it is set, else `label`.
fn tree_title<'s>(name: &'s str, label: &'s str) -> &'s str {
    if name.trim().is_empty() {
        label
    } else {
        name
    }
}

impl RibbonPanelDef {
    /// Item `index` of row `path`.
    pub fn item_at(&self, path: &[usize], index: usize) -> Option<&PanelItem> {
        row_at(&self.rows, path)?.items.get(index)
    }

    /// Its title in the Customize tree.
    pub fn tree_title(&self) -> &str {
        tree_title(&self.tree_name, &self.title)
    }

    /// The rows always shown.
    pub fn main_rows(&self) -> &[PanelRow] {
        let end = self
            .slideout_from
            .unwrap_or(self.rows.len())
            .min(self.rows.len());
        &self.rows[..end]
    }

    /// The rows of the slideout.
    pub fn slideout_rows(&self) -> &[PanelRow] {
        let start = self
            .slideout_from
            .unwrap_or(self.rows.len())
            .min(self.rows.len());
        &self.rows[start..]
    }

    /// Every button's and flyout's tool, depth first.
    pub fn tools(&self) -> Vec<&Tool> {
        let mut out = Vec::new();
        for item in items_deep(&self.rows) {
            match item {
                PanelItem::Button { tool, .. } => out.push(tool),
                PanelItem::Split(flyout) => out.extend(flyout.tools.iter()),
                _ => {}
            }
        }
        out
    }
}

/// How a panel on a tab gives way when the ribbon is too narrow for all.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Collapse {
    /// In the ribbon's own order.
    #[default]
    Auto,
    /// Never collapsed.
    Never,
    /// Only after the others.
    Last,
}

impl Collapse {
    pub const ALL: [Collapse; 3] = [Collapse::Auto, Collapse::Never, Collapse::Last];

    /// The name customization files give it; `None` for the default.
    pub fn key(self) -> Option<&'static str> {
        match self {
            Collapse::Auto => None,
            Collapse::Never => Some("NoCollapse"),
            Collapse::Last => Some("CollapseLast"),
        }
    }

    pub fn from_key(key: &str) -> Collapse {
        match key.trim() {
            "NoCollapse" => Collapse::Never,
            "CollapseLast" => Collapse::Last,
            _ => Collapse::Auto,
        }
    }
}

/// A ribbon tab of the user's: the panels it shows, by alias.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RibbonTabDef {
    pub alias: String,
    /// Its label: the text on the ribbon (`Text` in the file).
    pub title: String,
    /// Its title in the Customize tree (`<Name>`); empty: the label.
    pub tree_name: String,
    pub keytip: String,
    pub panels: Vec<String>,
    /// How its panels collapse, by alias; a panel not named collapses as
    /// the ribbon decides.
    pub collapse: Vec<(String, Collapse)>,
    pub extra: Vec<String>,
    /// A tab of the main file the user's file takes out.
    pub deleted: bool,
}

impl RibbonTabDef {
    /// Its title in the Customize tree.
    pub fn tree_title(&self) -> &str {
        tree_title(&self.tree_name, &self.title)
    }

    /// How panel `alias` collapses on this tab.
    pub fn collapse_of(&self, alias: &str) -> Collapse {
        self.collapse
            .iter()
            .find(|(a, _)| a == alias)
            .map_or(Collapse::Auto, |(_, c)| *c)
    }

    /// Panel `alias` collapses as `how` on this tab.
    pub fn set_collapse(&mut self, alias: &str, how: Collapse) {
        self.collapse.retain(|(a, _)| a != alias);
        if how != Collapse::Auto {
            self.collapse.push((alias.to_string(), how));
        }
    }
}

/// Where a row sits in a panel: the panel row, then for each sub-panel on
/// the way the item index of the sub-panel and the row inside it.
pub type RowPath = Vec<usize>;

/// A part of a panel the Customize window can pick.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Part {
    /// The dialog box launcher.
    Launcher,
    /// The `<SLIDEOUT>` line.
    Slideout,
    /// A row.
    Row(RowPath),
    /// Item `usize` of a row.
    Item(RowPath, usize),
    /// Entry `.2` (a tool or a separator, see [`SplitDef::entries`]) of the
    /// split button that is item `.1` of the row.
    Entry(RowPath, usize, usize),
}

/// The row at `path` in `rows`.
pub fn row_at<'r>(rows: &'r [PanelRow], path: &[usize]) -> Option<&'r PanelRow> {
    let (&first, rest) = path.split_first()?;
    let row = rows.get(first)?;
    match rest {
        [] => Some(row),
        [item, sub @ ..] => match row.items.get(*item)? {
            PanelItem::SubPanel(rows) => row_at(rows, sub),
            _ => None,
        },
    }
}

/// The rows the row at `path` is one of, and its index there.
pub fn rows_of_mut<'r>(
    rows: &'r mut Vec<PanelRow>,
    path: &[usize],
) -> Option<(&'r mut Vec<PanelRow>, usize)> {
    match path {
        [] => None,
        [index] => Some((rows, *index)),
        [first, item, rest @ ..] => match rows.get_mut(*first)?.items.get_mut(*item)? {
            PanelItem::SubPanel(sub) => rows_of_mut(sub, rest),
            _ => None,
        },
    }
}

/// The row at `path`, to change.
pub fn row_at_mut<'r>(rows: &'r mut Vec<PanelRow>, path: &[usize]) -> Option<&'r mut PanelRow> {
    let (rows, index) = rows_of_mut(rows, path)?;
    rows.get_mut(index)
}
