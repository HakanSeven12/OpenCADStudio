//! Block definition, attribute and reference editing dialogs.

use super::*;
use crate::ui::window::wblock::WblockMsg;
use crate::ui::window::attribute_editor::AttrMsg;
use crate::ui::window::block_definition::BlockDefMsg;

impl OpenCADStudio {
    /// The step of the action `name`, or `None` when it is not one of these.
    pub(super) fn ui_blocks_action(&mut self, name: &str, req: &Value) -> Result<Option<UiStep>, Value> {
        let msg = match name {
            "block_def_dialog" => self.ui_block_def_dialog(req)?,
            "wblock_dialog" => self.ui_wblock_dialog(req)?,
            "attr_editor" if self.attribute_editor.attr_editor_session.is_some() => self.ui_attr_editor(req)?,
            "attr_editor" => {
                return Err(failure("no_dialog", "The attribute editor is not open"));
            }
            "attdef_dialog" => self.ui_attdef_dialog(req)?,
            "attman_dialog" => self.ui_attman_dialog(req)?,
            "refedit_dialog" => self.ui_refedit_dialog(req)?,
            _ => return Ok(None),
        };
        Ok(Some(UiStep::Send(Box::new(msg))))
    }

    /// The open Block Definition dialog: `name=…`, `open_in_editor=0|1`,
    /// `base_on_screen=0|1`, `base_x=…`, `base_y=…`, `base_z=…`,
    /// `objects_on_screen=0|1`, `create_empty`, `select_objects`.
    fn ui_block_def_dialog(&mut self, req: &Value) -> Result<Message, Value> {
        if self.block_dialogs.block_definition.is_none() {
            return Err(failure(
                "no_dialog",
                "The Block Definition dialog is not open",
            ));
        }
        let value = string(req, "value")?;
        let (key, v) = value.split_once('=').unwrap_or((value, ""));
        let on = v == "1";
        Ok(match key {
            "name" => Message::BlockDef(BlockDefMsg::NameSelect(v.to_string())),
            "open_in_editor" => Message::BlockDef(BlockDefMsg::OpenInEditor(on)),
            "base_on_screen" => Message::BlockDef(BlockDefMsg::BaseOnScreen(on)),
            // A typed base coordinate is authoritative: the single
            // message clears the on-screen pick and stores the value
            // atomically, so field order no longer changes the result.
            "base_x" => Message::BlockDef(BlockDefMsg::BaseX(v.to_string())),
            "base_y" => Message::BlockDef(BlockDefMsg::BaseY(v.to_string())),
            "base_z" => Message::BlockDef(BlockDefMsg::BaseZ(v.to_string())),
            "objects_on_screen" => Message::BlockDef(BlockDefMsg::ObjectsOnScreen(on)),
            "create_empty" => Message::BlockDef(BlockDefMsg::CreateEmpty),
            "select_objects" => Message::BlockDef(BlockDefMsg::SelectObjects),
            "mode" => {
                use crate::ui::window::block_definition::BlockObjectMode;
                let mode = match v.to_ascii_lowercase().as_str() {
                    "retain" => BlockObjectMode::Retain,
                    "convert" => BlockObjectMode::Convert,
                    "delete" => BlockObjectMode::Delete,
                    _ => {
                        return Err(failure(
                            "invalid_value",
                            "mode is retain, convert or delete",
                        ))
                    }
                };
                Message::BlockDef(BlockDefMsg::ObjectMode(mode))
            }
            "annotative" => Message::BlockDef(BlockDefMsg::Annotative(on)),
            "match_orientation" => Message::BlockDef(BlockDefMsg::MatchOrientation(on)),
            "scale_uniformly" => Message::BlockDef(BlockDefMsg::ScaleUniformly(on)),
            "allow_exploding" => Message::BlockDef(BlockDefMsg::AllowExploding(on)),
            "unit" => {
                let unit = v
                    .trim()
                    .parse::<i16>()
                    .or_else(|_| match v.to_ascii_lowercase().as_str() {
                        "inch" | "inches" => Ok(1),
                        "foot" | "feet" => Ok(2),
                        "mm" => Ok(4),
                        "cm" => Ok(5),
                        "m" | "meter" | "meters" => Ok(6),
                        _ => Err(()),
                    })
                    .map_err(|_| {
                        failure("invalid_value", "unit is an insertion unit code or name")
                    })?;
                Message::BlockDef(BlockDefMsg::Unit(unit))
            }
            "description" => Message::BlockDef(BlockDefMsg::Description(v.to_string())),
            "hyperlink" => Message::BlockDef(BlockDefMsg::Hyperlink),
            _ => return Err(failure("invalid_value", "Unknown block definition field")),
        })
    }

    fn ui_wblock_dialog(&mut self, req: &Value) -> Result<Message, Value> {
        if self.dialogs.wblock.is_none() {
            return Err(failure("no_dialog", "The Write Block dialog is not open"));
        }
        let value = string(req, "value")?;
        let (key, v) = value.split_once('=').unwrap_or((value, ""));
        use crate::ui::window::wblock::{WblockObjectMode, WblockSourceMode};
        Ok(match key {
            "source" => {
                let mode = match v.to_ascii_lowercase().as_str() {
                    "block" => WblockSourceMode::Block,
                    "entire" | "drawing" => WblockSourceMode::EntireDrawing,
                    "objects" | "object" => WblockSourceMode::Objects,
                    _ => {
                        return Err(failure(
                            "invalid_value",
                            "source is block, entire or objects",
                        ))
                    }
                };
                Message::Wblock(WblockMsg::SourceMode(mode))
            }
            "block" => Message::Wblock(WblockMsg::BlockSelect(v.to_string())),
            "base_x" => Message::Wblock(WblockMsg::BaseX(v.to_string())),
            "base_y" => Message::Wblock(WblockMsg::BaseY(v.to_string())),
            "base_z" => Message::Wblock(WblockMsg::BaseZ(v.to_string())),
            "object_mode" => {
                let mode = match v.to_ascii_lowercase().as_str() {
                    "retain" => WblockObjectMode::Retain,
                    "convert" => WblockObjectMode::Convert,
                    "delete" => WblockObjectMode::Delete,
                    _ => {
                        return Err(failure(
                            "invalid_value",
                            "object_mode is retain, convert or delete",
                        ))
                    }
                };
                Message::Wblock(WblockMsg::ObjectMode(mode))
            }
            "file" => Message::Wblock(WblockMsg::FilePath(v.to_string())),
            "unit" => {
                let unit = v
                    .trim()
                    .parse::<i16>()
                    .or_else(|_| match v.to_ascii_lowercase().as_str() {
                        "inch" | "inches" => Ok(1),
                        "foot" | "feet" => Ok(2),
                        "mm" => Ok(4),
                        "cm" => Ok(5),
                        "m" | "meter" | "meters" => Ok(6),
                        _ => Err(()),
                    })
                    .map_err(|_| {
                        failure("invalid_value", "unit is an insertion unit code or name")
                    })?;
                Message::Wblock(WblockMsg::Unit(unit))
            }
            _ => return Err(failure("invalid_value", "Unknown write block dialog field")),
        })
    }

    /// One field of the open attribute definition dialog: `tag=…`,
    /// `prompt=…`, `default=…`, `justify=MC`, `style=…`, `height=…`,
    /// `rotation=…`, `width=…`, `on_screen=0|1`, `x=…` / `y=…` / `z=…`,
    /// `mode=<bit>:0|1`, `annotative=0|1`, `align_below=0|1`, `edit_value`, `dismiss`.
    fn ui_attr_editor(&mut self, req: &Value) -> Result<Message, Value> {
        use crate::ui::window::attribute_editor::{AttrAnswer, AttrTab};
        let value = string(req, "value")?;
        let (key, v) = value.split_once('=').unwrap_or((value, ""));
        let idx = self.attribute_editor.attr_editor_selected;
        Ok(match key {
            "tab" => Message::Attr(AttrMsg::EditorTab(match v {
                "text" => AttrTab::TextOptions,
                "properties" => AttrTab::Properties,
                _ => AttrTab::Attribute,
            })),
            "row" => Message::Attr(AttrMsg::EditorSelect(
                v.parse::<usize>()
                    .map_err(|_| failure("invalid_value", "row=<n>"))?,
            )),
            "value" => Message::Attr(AttrMsg::EditorInput {
                idx,
                value: v.into(),
            }),
            "style" => Message::Attr(AttrMsg::EditorTextStyle(v.into())),
            "justify" => Message::Attr(AttrMsg::EditorJustify(v.into())),
            "height" => Message::Attr(AttrMsg::EditorHeight(v.into())),
            "rotation" => Message::Attr(AttrMsg::EditorRotation(v.into())),
            "width" => Message::Attr(AttrMsg::EditorWidth(v.into())),
            "oblique" => Message::Attr(AttrMsg::EditorOblique(v.into())),
            "boundary" => Message::Attr(AttrMsg::EditorBoundary(v.into())),
            "backwards" => Message::Attr(AttrMsg::EditorBackwards(v == "1")),
            "upside_down" => Message::Attr(AttrMsg::EditorUpsideDown(v == "1")),
            "annotative" => Message::Attr(AttrMsg::EditorAnnotative(v == "1")),
            "layer" => Message::Attr(AttrMsg::EditorLayer(v.into())),
            "linetype" => Message::Attr(AttrMsg::EditorLinetype(v.into())),
            "color" => Message::Attr(AttrMsg::EditorColor(v.into())),
            "apply" => Message::Attr(AttrMsg::EditorApply),
            "ok" => Message::Attr(AttrMsg::EditorOk),
            "cancel" => Message::Attr(AttrMsg::EditorCancel),
            "help" => Message::Attr(AttrMsg::EditorHelp),
            "select_block" => Message::Attr(AttrMsg::EditorSelectBlock),
            "answer" => Message::Attr(AttrMsg::EditorAnswer(match v {
                "save" => AttrAnswer::Save,
                "discard" => AttrAnswer::Discard,
                _ => AttrAnswer::Stay,
            })),
            "dismiss" => Message::Attr(AttrMsg::EditorDismissError),
            "edit_value" => Message::Attr(AttrMsg::EditorEditValue),
            "insert_field" => Message::Attr(AttrMsg::EditorInsertField),
            _ => return Err(failure("invalid_value", "Unknown attribute editor field")),
        })
    }

    fn ui_attdef_dialog(&mut self, req: &Value) -> Result<Message, Value> {
        use crate::ui::window::attdef_dialog::{AttdefDialogMsg as M, JustifyChoice};
        let value = string(req, "value")?;
        let (key, v) = value.split_once('=').unwrap_or((value, ""));
        let on = v == "1";
        let editing = self.focus_dialog(crate::app::ModalKind::AttDefEdit);
        Ok(Message::AttdefDialog(match key {
            "tag" if editing => M::EditTag(v.into()),
            "prompt" if editing => M::EditPrompt(v.into()),
            "default" if editing => M::EditDefault(v.into()),
            "tag" => M::Tag(v.into()),
            "prompt" => M::Prompt(v.into()),
            "default" => M::Default(v.into()),
            "style" => M::Style(v.into()),
            "height" => M::Height(v.into()),
            "rotation" => M::Rotation(v.into()),
            "width" => M::Width(v.into()),
            "on_screen" => M::OnScreen(on),
            "annotative" => M::Annotative(on),
            "align_below" => M::AlignBelow(on),
            "edit_value" => M::EditValue,
            "dismiss" => M::DismissError,
            "insert_field" if editing => M::EditInsertField,
            "insert_field" => M::InsertField,
            "x" => M::Coord(0, v.into()),
            "y" => M::Coord(1, v.into()),
            "z" => M::Coord(2, v.into()),
            "justify" => M::Justify(JustifyChoice(
                crate::modules::draw::draw::attdef::Justify::from_keyword(v)
                    .ok_or_else(|| failure("invalid_value", "Unknown justification"))?,
            )),
            "mode" => {
                let (bit, state) = v.split_once(':').unwrap_or((v, "1"));
                let bit = bit
                    .parse::<u8>()
                    .map_err(|_| failure("invalid_value", "mode=<bit>:0|1"))?;
                M::Mode(bit, state == "1")
            }
            _ => return Err(failure("invalid_value", "Unknown attdef dialog field")),
        }))
    }

    /// The open Block Attribute Manager: `block=<name>`, `select=<row>`,
    /// `up`, `down`, `remove`, `edit`, `tab=attribute|text|properties`,
    /// `tag=…`, `prompt=…`, `default=…`, `mode=<invisible|verify|preset|multiline>:0|1`,
    /// `style=…`, `justify=MC`, `height=…`, `rotation=…`, `width=…`, `oblique=…`,
    /// `boundary=…`, `annotative=0|1`, `backwards=0|1`, `upside_down=0|1`,
    /// `layer=…`, `linetype=…`, `color=…`, `lineweight=…`, `column=<name>:0|1`,
    /// `more_columns`, `apply_existing=0|1`, `emphasize=0|1`, `live=0|1`,
    /// `pick`, `sync`, `apply`, `ok`, `cancel`.
    fn ui_attman_dialog(&mut self, req: &Value) -> Result<Message, Value> {
        use crate::ui::window::attman_dialog::{AttManMsg as A, Column, EditTab};
        let Some(state) = self.attribute_dialogs.attman.as_ref() else {
            return Err(failure("no_dialog", "The attribute manager is not open"));
        };
        let value = string(req, "value")?;
        let (key, v) = value.split_once('=').unwrap_or((value, ""));
        let on = v == "1";
        Ok(Message::AttMan(match key {
            "block" => A::Block(
                state
                    .blocks
                    .iter()
                    .position(|b| b.name.eq_ignore_ascii_case(v))
                    .ok_or_else(|| failure("invalid_value", "No such attributed block"))?,
            ),
            "select" => A::Select(
                v.parse()
                    .ok()
                    .filter(|r: &usize| *r < state.rows.len())
                    .ok_or_else(|| failure("invalid_value", "No such row"))?,
            ),
            "up" => A::MoveUp,
            "down" => A::MoveDown,
            "remove" => A::Remove,
            "edit" => A::ToggleEdit,
            "tab" => A::Tab(match v {
                "text" => EditTab::Text,
                "properties" => EditTab::Properties,
                _ => EditTab::Attribute,
            }),
            "tag" => A::Tag(v.into()),
            "prompt" => A::Prompt(v.into()),
            "default" => A::Default(v.into()),
            "mode" => {
                let (mode, state) = v.split_once(':').unwrap_or((v, "1"));
                let mode = match mode {
                    "invisible" => "invisible",
                    "verify" => "verify",
                    "preset" => "preset",
                    "multiline" => "multiline",
                    _ => return Err(failure("invalid_value", "Unknown mode")),
                };
                A::Mode(mode, state == "1")
            }
            "style" => A::Style(v.into()),
            "justify" => A::Justify(
                crate::modules::draw::draw::attdef::Justify::from_keyword(v)
                    .ok_or_else(|| failure("invalid_value", "Unknown justification"))?,
            ),
            "height" => A::Height(v.into()),
            "rotation" => A::Rotation(v.into()),
            "width" => A::Width(v.into()),
            "oblique" => A::Oblique(v.into()),
            "boundary" => A::Boundary(v.into()),
            "annotative" => A::Annotative(on),
            "backwards" => A::Backwards(on),
            "upside_down" => A::UpsideDown(on),
            "layer" => A::Layer(v.into()),
            "linetype" => A::Linetype(v.into()),
            "color" => A::Color(v.into()),
            "lineweight" => A::Lineweight(v.into()),
            "column" => {
                let (name, state) = v.split_once(':').unwrap_or((v, "1"));
                A::Column(
                    Column::from_name(name)
                        .ok_or_else(|| failure("invalid_value", "Unknown column"))?,
                    state == "1",
                )
            }
            "more_columns" => A::MoreColumns,
            "apply_existing" => A::ApplyExisting(on),
            "emphasize" => A::Emphasize(on),
            "live" => A::Live(on),
            "pick" => A::PickBlock,
            "sync" => A::Sync,
            "apply" => A::Apply,
            "ok" => A::Ok,
            "cancel" => A::Cancel,
            _ => return Err(failure("invalid_value", "Unknown attribute manager field")),
        }))
    }

    /// The Edit Reference dialog, one field per call: "level=<n>" (0 =
    /// the picked reference), "nested=0|1" (pick the working set in the
    /// drawing), "attributes=0|1", "lock=0|1", "unique=0|1", "ok" or
    /// "cancel".
    fn ui_refedit_dialog(&mut self, req: &Value) -> Result<Message, Value> {
        use crate::ui::window::refedit_dialog::RefEditDialogMsg as R;
        if !self.focus_dialog(crate::app::ModalKind::RefEdit) {
            return Err(failure(
                "no_dialog",
                "The Reference Edit dialog is not open",
            ));
        }
        let spec = string(req, "value")?;
        let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
        let flag = || match value {
            "1" => Ok(true),
            "0" => Ok(false),
            _ => Err(failure("invalid_value", spec)),
        };
        Ok(if key == "cancel" {
            Message::CloseModal
        } else {
            Message::RefEditDialog(match key {
                "ok" => R::Ok,
                "level" => {
                    R::Level(value.parse().map_err(|_| failure("invalid_value", spec))?)
                }
                "nested" => R::Nested(flag()?),
                "attributes" => R::Attributes(flag()?),
                "lock" => R::Lock(flag()?),
                "unique" => R::Unique(flag()?),
                _ => return Err(failure("invalid_value", "Unknown Reference Edit field")),
            })
        })
    }
}
