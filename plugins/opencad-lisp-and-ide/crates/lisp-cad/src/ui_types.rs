use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HorizontalAlign {
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VerticalAlign {
    Top,
    Middle,
    Bottom,
}

/// Emphasis style for [`DialogControl::StyledText`], matching `ocs_plugin_api::dialog::TextStyle`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TextStyle {
    #[default]
    Normal,
    Muted,
    Strong,
    Heading,
    Success,
    Warning,
    Danger,
}

/// A single interactive control inside a dialog row.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum DialogControl {
    InfoText {
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        align_h: Option<HorizontalAlign>,
    },
    Text {
        id: String,
        label: String,
        default: String,
    },
    Number {
        id: String,
        label: String,
        default: f64,
        min: Option<f64>,
        max: Option<f64>,
        step: Option<f64>,
    },
    Checkbox {
        id: String,
        label: String,
        default: bool,
    },
    Choice {
        id: String,
        label: String,
        options: Vec<String>,
        default_index: usize,
    },
    Color {
        id: String,
        label: String,
        default: [u8; 3],
    },
    FilePicker {
        id: String,
        label: String,
        default_path: String,
        filter_name: String,
        extensions: Vec<String>,
        save: bool,
    },
    Fields {
        id: String,
        title: Option<String>,
        controls: Vec<DialogControl>,
        #[serde(default)]
        collapsed: bool,
    },
    Table {
        id: String,
        label: Option<String>,
        headers: Vec<String>,
        rows: Vec<Vec<String>>,
        #[serde(default = "default_true")]
        allow_add: bool,
        #[serde(default = "default_true")]
        allow_delete: bool,
    },
    Button {
        id: String,
        label: String,
        #[serde(default)]
        action: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        align_h: Option<HorizontalAlign>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        width: Option<f32>,
    },
    Row {
        controls: Vec<DialogControl>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        align_h: Option<HorizontalAlign>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        align_v: Option<VerticalAlign>,
    },
    Column {
        controls: Vec<DialogControl>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        align_h: Option<HorizontalAlign>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        align_v: Option<VerticalAlign>,
    },
    /// A display-only text label with an explicit ID so its text can be dynamically updated.
    Label {
        id: String,
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        align_h: Option<HorizontalAlign>,
    },
    /// Static text rendered with a semantic theme emphasis style.
    StyledText {
        text: String,
        #[serde(default)]
        style: TextStyle,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        align_h: Option<HorizontalAlign>,
    },
    /// A static SVG vector image (loaded from file or generated from declarative LISP shapes).
    Svg {
        id: String,
        svg: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        height: Option<f32>,
    },
    /// A directory/folder path entry with a native Browse button.
    FolderPicker {
        id: String,
        label: String,
        default_path: String,
    },
    /// A date input field with a popup calendar picker.
    Date {
        id: String,
        label: String,
        default: String,
        #[serde(default)]
        format: String,
    },
    /// Bounded numeric slider with live readout (API v35).
    Slider {
        id: String,
        label: String,
        default: f64,
        min: f64,
        max: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        step: Option<f64>,
    },
    /// Mutually exclusive radio button group (API v35).
    RadioGroup {
        id: String,
        label: String,
        options: Vec<String>,
        default_index: usize,
        #[serde(default)]
        horizontal: bool,
    },
    /// Scrollable single- or multi-select list box (API v35).
    ListBox {
        id: String,
        label: String,
        options: Vec<String>,
        #[serde(default)]
        default_selected: Vec<usize>,
        #[serde(default)]
        multi_select: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        height: Option<f32>,
    },
    /// Masked password text field (API v35).
    Password {
        id: String,
        label: String,
        default: String,
    },
    /// Clickable SVG image button with optional label (API v35).
    ImageButton {
        id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
        svg: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        height: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        action: Option<String>,
    },
}

impl DialogControl {
    pub fn id(&self) -> Option<&str> {
        match self {
            Self::InfoText { .. }
            | Self::StyledText { .. }
            | Self::Row { .. }
            | Self::Column { .. } => None,
            Self::Label { id, .. }
            | Self::Svg { id, .. }
            | Self::Text { id, .. }
            | Self::Number { id, .. }
            | Self::Checkbox { id, .. }
            | Self::Choice { id, .. }
            | Self::Color { id, .. }
            | Self::FilePicker { id, .. }
            | Self::FolderPicker { id, .. }
            | Self::Date { id, .. }
            | Self::Slider { id, .. }
            | Self::RadioGroup { id, .. }
            | Self::ListBox { id, .. }
            | Self::Password { id, .. }
            | Self::ImageButton { id, .. }
            | Self::Fields { id, .. }
            | Self::Table { id, .. }
            | Self::Button { id, .. } => Some(id.as_str()),
        }
    }
}

fn default_true() -> bool {
    true
}

/// A horizontal row of controls inside a dialog.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DialogRow {
    pub controls: Vec<DialogControl>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub align_h: Option<HorizontalAlign>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub align_v: Option<VerticalAlign>,
}

impl DialogRow {
    pub fn new(controls: Vec<DialogControl>) -> Self {
        Self {
            controls,
            align_h: None,
            align_v: None,
        }
    }

    pub fn single(control: DialogControl) -> Self {
        Self {
            controls: vec![control],
            align_h: None,
            align_v: None,
        }
    }

    pub fn with_align_h(mut self, align: HorizontalAlign) -> Self {
        self.align_h = Some(align);
        self
    }

    pub fn with_align_v(mut self, align: VerticalAlign) -> Self {
        self.align_v = Some(align);
        self
    }
}

/// Definition of a modal dialog requested by a plugin or Lisp script.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DialogDef {
    pub title: String,
    pub rows: Vec<DialogRow>,
    pub submit_label: String,
    pub cancel_label: String,
    #[serde(default)]
    pub width: Option<f32>,
    #[serde(default)]
    pub validate_on_submit: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub disabled: Vec<String>,
}

impl DialogDef {
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            rows: Vec::new(),
            submit_label: "OK".to_string(),
            cancel_label: "Cancel".to_string(),
            width: None,
            validate_on_submit: false,
            disabled: Vec::new(),
        }
    }
}

/// Definition of a persistent dockable side panel / palette.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PanelDef {
    pub id: String,
    pub title: String,
    pub controls: Vec<DialogControl>,
    #[serde(default)]
    pub width: Option<f32>,
    #[serde(default)]
    pub command: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
}

impl PanelDef {
    pub fn new(id: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            controls: Vec::new(),
            width: None,
            command: None,
            style: Some("form".to_string()),
        }
    }
}

/// Value returned by or updated on an interactive control.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum DialogValue {
    Text(String),
    Number(f64),
    Bool(bool),
    Choice { index: usize, text: String },
    Color([u8; 3]),
    FilePath(String),
    Fields(HashMap<String, DialogValue>),
    Table(Vec<Vec<String>>),
    ChoiceOptions {
        options: Vec<String>,
        selected_index: usize,
    },
    Enabled(bool),
    Visible(bool),
    MultiChoice {
        indices: Vec<usize>,
        texts: Vec<String>,
    },
}

/// An interaction event emitted by a control inside an open dialog.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DialogEvent {
    pub control_id: String,
    pub action: String,
    pub value: Option<DialogValue>,
    pub current_values: HashMap<String, DialogValue>,
}

/// The plugin or Lisp runtime response to a [`DialogEvent`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum DialogActionResponse {
    UpdateValues(HashMap<String, DialogValue>),
    ReplaceDialog(Box<DialogDef>),
    Submit,
    Close,
    None,
}

/// Response returned to the Lisp engine after dialog interaction.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum DialogResponse {
    Cancelled,
    Submitted(HashMap<String, DialogValue>),
}
