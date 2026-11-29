//! The data the views put in messages and the application handles: which
//! colour a picker edits, which style manager an action targets, the layer
//! state rows. Kept here so the views name them without the application.


/// Which Options colour the interface colour picker is editing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiColor {
    ModelBackground,
    PaperBackground,
    DeskBackground,
    /// One of the six theme colours, by its row in Options.
    Theme(usize),
    Crosshair,
    SnapMarker,
    CommandText,
}

/// Where a colour chosen in the standalone palette window should be applied.
#[derive(Debug, Clone)]
pub enum ColorPickTarget {
    Gradient(u8),
    GraphicAttributesLine,
    GraphicAttributesSolid,
    DimStyle(&'static str),
    MLeader(&'static str),
    Table(&'static str),
    /// Plot-style colour override for the currently selected ACI entry.
    PlotStyle,
    /// Selected entities' colour (left properties panel).
    Properties,
    /// The MTEXT editor's background mask colour.
    MTextMask,
    /// Selected entities' background colour (hatch / MTEXT background row).
    PropertiesBg,
    /// A named per-entity Properties colour field.
    PropertiesField(String),
    /// An input of a node graph card.
    GraphPort(graph::Port),
    /// Current creation colour (ribbon).
    Ribbon,
    /// The ribbon's displayed layer, independent of Layer Manager selection.
    RibbonLayer(String),
    /// A layer's colour, by layer name.
    Layer(String),
    /// A layer's colour override in one layout viewport.
    LayerViewport(String, document::Handle),
    /// A saved layer-state layer's colour, by editor row index.
    LayerState(usize),
    /// The MText editor's selection (or global) colour.
    MText,
    /// An Options interface colour (true colour only).
    Interface(UiColor),
    /// A colour of the view Background dialog: 0 solid, 1 top, 2 middle, 3 bottom.
    ViewBackground(u8),
    /// The selected attribute of the enhanced attribute editor.
    AttrEditor,
}

/// A property group controlled by a layer state's restore mask.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayerStateProperty {
    On,
    Frozen,
    Locked,
    Plot,
    NewViewport,
    Color,
    LineType,
    LineWeight,
    PlotStyle,
    Transparency,
}

/// A boolean saved for one layer inside a named layer state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayerStateLayerFlag {
    On,
    Frozen,
    Locked,
    Plot,
    NewViewport,
}

#[derive(Debug, Clone, Copy)]
pub enum ArrowKey {
    Up,
    Down,
    Left,
    Right,
}

/// Which style manager an operation targets. Carried by the shared rename
/// messages so one handler can dispatch to the right storage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StyleKind {
    Text,
    Dim,
    Table,
    MLeader,
    MLine,
    Linetype,
}

/// What a ticked layer does when the drawing has one of the same name.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OnConflict {
    #[default]
    Skip,
    /// The drawing's layer takes the imported layer's properties.
    Overwrite,
    /// The imported layer comes in under a free name: `Walls (2)`.
    Rename,
}

#[derive(Clone, Debug)]
pub enum LayerImportMsg {
    Pick,
    #[cfg(not(target_arch = "wasm32"))]
    Picked(std::path::PathBuf),
    /// Web: the picked drawing, already parsed.
    #[cfg(target_arch = "wasm32")]
    PickedWeb(Result<Option<(String, Box<document::Document>)>, String>),
    Toggle(usize),
    All(bool),
    /// Tick only the layers the drawing hasn't got.
    OnlyNew,
    BringGroups(bool),
    Search(String),
    OnConflict(OnConflict),
    Import,
    Close,
}
