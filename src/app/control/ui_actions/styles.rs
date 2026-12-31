//! Dimension, multileader and text styles, and the annotation scale lists.

use super::*;
use crate::ui::messages::StyleRenameMsg;
use crate::ui::style::scale_manager::ScaleRenameMsg;
use crate::ui::style::textstyle::TextStyleMsg;
use crate::ui::style::scale_manager::ScaleManagerMsg;
use crate::ui::style::mleaderstyle::MLeaderMsg;
use crate::ui::style::anno_object_scale::AnnoObjectMsg;

/// The fields of the Dimension Style window's settings face, as the window
/// names them.
const DIM_STYLE_FIELDS: &[&str] = &[
    "dimdle",
    "dimdli",
    "dimexe",
    "dimexo",
    "dimfxl",
    "dimasz",
    "dimcen",
    "dimbreak",
    "dimjogang",
    "dimjag",
    "dimtxt",
    "dimtfac",
    "dimgap",
    "dimscale",
    "dimrnd",
    "prefix",
    "suffix",
    "dimlfac",
    "dimmzf",
    "dimmzs",
    "dimaltf",
    "dimaltrnd",
    "alt_prefix",
    "alt_suffix",
    "dimaltmzf",
    "dimaltmzs",
    "dimtp",
    "dimtm",
    "dimtxsty",
    "center",
    "dimarcsym",
    "dimtad",
    "dimjust",
    "dimtxtdirection",
    "text_align",
    "fit",
    "dimtmove",
    "scale_mode",
    "dimlunit",
    "dimdec",
    "dimfrac",
    "dimdsep",
    "dimaunit",
    "dimadec",
    "dimaltu",
    "dimaltd",
    "dimalttd",
    "alt_place",
    "tol_method",
    "dimtdec",
    "dimtolj",
    "dimtaln",
    "dimsd1",
    "dimsd2",
    "dimse1",
    "dimse2",
    "dimfxlon",
    "frame",
    "annotative",
    "dimsoxd",
    "dimupt",
    "dimtofl",
    "dimalt",
    "layout_only",
    "dimazin.lead",
    "dimazin.trail",
    "dimzin.lead",
    "dimzin.trail",
    "dimzin.feet",
    "dimzin.inch",
    "dimaltz.lead",
    "dimaltz.trail",
    "dimaltz.feet",
    "dimaltz.inch",
    "dimtzin.lead",
    "dimtzin.trail",
    "dimtzin.feet",
    "dimtzin.inch",
    "dimalttz.lead",
    "dimalttz.trail",
    "dimalttz.feet",
    "dimalttz.inch",
    "dimclrd",
    "dimclre",
    "dimclrt",
    "fill",
    "dimltype",
    "dimltex1",
    "dimltex2",
    "dimlwd",
    "dimlwe",
];

impl OpenCADStudio {
    /// The step of the action `name`, or `None` when it is not one of these.
    pub(super) fn ui_styles_action(&mut self, name: &str, req: &Value) -> Result<Option<UiStep>, Value> {
        let msg = match name {
            "dim_inspect_dialog" => self.ui_dim_inspect_dialog(req)?,
            "mleader_style_dialog" => self.ui_mleader_style_dialog(req)?,
            "anno_scale_prompt" => self.ui_anno_scale_prompt(req)?,
            "text_style_dialog" => self.ui_text_style_dialog(req)?,
            "dimstyle_dialog" => self.ui_dimstyle_dialog(req)?,
            "object_scale_dialog" => self.ui_object_scale_dialog(req)?,
            "scale_list_dialog" => self.ui_scale_list_dialog(req)?,
            _ => return Ok(None),
        };
        Ok(Some(UiStep::Send(Box::new(msg))))
    }

    /// The Inspection Dimension window, one field per call:
    /// "shape=round|angular|none", "label_on=0|1", "label=<text>",
    /// "rate_on=0|1", "rate=<text>", "select", "remove", "ok" or
    /// "cancel".
    fn ui_dim_inspect_dialog(&mut self, req: &Value) -> Result<Message, Value> {
        use crate::entities::dim_inspect::Shape;
        use crate::ui::window::dim_inspect_dialog::DimInspectMsg as D;
        if !self.focus_dialog(crate::app::ModalKind::DimInspect) {
            return Err(failure(
                "no_dialog",
                "The Inspection Dimension window is not open",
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
            Message::DimInspect(match key {
                "shape" => D::Shape(match value {
                    "angular" => Shape::Angular,
                    "none" => Shape::None,
                    "round" => Shape::Round,
                    _ => return Err(failure("invalid_value", spec)),
                }),
                "label_on" => D::LabelOn(flag()?),
                "label" => D::Label(value.to_string()),
                "rate_on" => D::RateOn(flag()?),
                "rate" => D::Rate(value.to_string()),
                "select" => D::Select,
                "remove" => D::Remove,
                "ok" => D::Ok,
                _ => {
                    return Err(failure(
                        "invalid_value",
                        "Unknown Inspection Dimension field",
                    ))
                }
            })
        })
    }

    /// The Multileader Style window, one field per call. Manager:
    /// "select=<style>", "filter=all|used", "set_current", "new",
    /// "modify", "delete", "delete_yes", "delete_no", "help", "close".
    /// New: "name=<text>", "start=<style>", "annotative=0|1",
    /// "continue", "create_cancel", "notice_close". Modify:
    /// "tab=0|1|2", "value=<field>:<text>" (arrowhead_size, break_gap,
    /// max_points, landing_distance, scale_factor, text_height,
    /// landing_gap, block_scale, line_color, text_color, block_color),
    /// "toggle=<field>" (enable_landing, enable_dogleg, annotative,
    /// text_frame, text_always_left, extend_leader),
    /// "set=<field>:<code>" (path_type, content_type, text_angle_type,
    /// text_attachment_direction, text_*_attachment,
    /// block_content_connection, first_seg_angle, second_seg_angle),
    /// "handle=<field>:<name|other>" (line_type_handle,
    /// arrowhead_handle, text_style_handle, block_content_handle),
    /// "lineweight=<1/100 mm|-1|-2|-3>", "constraint=<key>:0|1",
    /// "scale_layout=0|1", "color_list=<field>" (line_color,
    /// text_color, block_color, line_type, line_weight),
    /// "pick=<name>", "pick_ok", "pick_cancel", "pick_load",
    /// "load_file", "load_path=<.lin path>", "load_toggle=<linetype>",
    /// "load_ok", "load_cancel",
    /// "reload=this|all|skip|skip_rest|cancel",
    /// "default_text",
    /// "text_styles", "ok", "cancel".
    fn ui_mleader_style_dialog(&mut self, req: &Value) -> Result<Message, Value> {
        if !self.focus_dialog(crate::app::ModalKind::MLeaderStyle) {
            return Err(failure(
                "no_dialog",
                "The Multileader Style window is not open",
            ));
        }
        use crate::ui::style::mleaderstyle::MlsMsg as M;
        let spec = string(req, "value")?;
        let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
        let (field, arg) = value.split_once(':').unwrap_or((value, ""));
        let known = |names: &[&'static str]| -> Result<&'static str, Value> {
            names
                .iter()
                .find(|name| **name == field)
                .copied()
                .ok_or_else(|| failure("invalid_value", "Unknown Multileader Style field"))
        };
        let dlg = Message::MLeaderStyleDlg;
        Ok(match key {
            "select" => dlg(M::Select(value.to_string())),
            "filter" => dlg(M::ListFilter(value == "used")),
            "set_current" => dlg(M::SetCurrent),
            "new" => dlg(M::New),
            "modify" => dlg(M::Modify),
            "delete" => dlg(M::Delete),
            "delete_yes" => dlg(M::DeleteAnswer(true)),
            "delete_no" => dlg(M::DeleteAnswer(false)),
            "help" => dlg(M::Help),
            "close" => Message::CloseModal,
            "name" => dlg(M::CreateName(value.to_string())),
            "start" => dlg(M::CreateStart(value.to_string())),
            "annotative" => dlg(M::CreateAnnotative(value == "1")),
            "continue" => dlg(M::CreateContinue),
            "create_cancel" => dlg(M::CreateCancel),
            "notice_close" => dlg(M::NoticeClose),
            "tab" => dlg(M::Tab(value.parse().unwrap_or(0))),
            "value" => Message::MLeader(MLeaderMsg::StyleEdit {
                field: known(&[
                    "arrowhead_size",
                    "break_gap",
                    "max_points",
                    "landing_distance",
                    "scale_factor",
                    "text_height",
                    "landing_gap",
                    "block_scale",
                    "line_color",
                    "text_color",
                    "block_color",
                ])?,
                value: arg.to_string(),
            }),
            "toggle" => Message::MLeader(MLeaderMsg::StyleToggle(known(&[
                "enable_landing",
                "enable_dogleg",
                "annotative",
                "text_frame",
                "text_always_left",
                "extend_leader",
            ])?)),
            "set" => Message::MLeader(MLeaderMsg::StyleSetEnum {
                field: known(&[
                    "path_type",
                    "content_type",
                    "text_angle_type",
                    "text_attachment_direction",
                    "text_left_attachment",
                    "text_right_attachment",
                    "text_top_attachment",
                    "text_bottom_attachment",
                    "block_content_connection",
                    "first_seg_angle",
                    "second_seg_angle",
                ])?,
                value: arg.to_string(),
            }),
            "handle" => Message::MLeader(MLeaderMsg::StyleSetHandle {
                field: known(&[
                    "line_type_handle",
                    "arrowhead_handle",
                    "text_style_handle",
                    "block_content_handle",
                ])?,
                value: if arg == "other" {
                    crate::ui::style::mleaderstyle::OTHER.to_string()
                } else {
                    arg.to_string()
                },
            }),
            "lineweight" => Message::MLeader(MLeaderMsg::StyleLineWeightChanged(
                document::types::LineWeight::from_value(value.parse().unwrap_or(-2)),
            )),
            "constraint" => dlg(M::Constraint(
                known(&["max_points", "first_angle", "second_angle"])?,
                arg == "1",
            )),
            "scale_layout" => dlg(M::ScaleToLayout(value == "1")),
            "color_list" => Message::MLeader(MLeaderMsg::ColorMore(known(&[
                "line_color",
                "text_color",
                "block_color",
                "line_type",
                "line_weight",
            ])?)),
            "pick" => dlg(M::PickChoice(value.to_string())),
            "pick_ok" => dlg(M::PickOk),
            "pick_cancel" => dlg(M::PickCancel),
            "pick_load" => dlg(M::PickLoad),
            "load_file" => dlg(M::LoadFile),
            // The file Load Linetypes' File… would pick, by path.
            #[cfg(not(target_arch = "wasm32"))]
            "load_path" => dlg(M::LoadFileChosen(Some(
                crate::io::PickedLinetypeFile::read(std::path::Path::new(value))
                    .map_err(|error| failure("invalid_value", error.to_string()))?,
            ))),
            "load_toggle" => dlg(M::LoadToggle(value.to_string())),
            "load_ok" => dlg(M::LoadOk),
            "load_cancel" => dlg(M::LoadCancel),
            "reload" => {
                use crate::ui::style::mleaderstyle::Reload;
                dlg(M::ReloadAnswer(match value {
                    "this" => Reload::This,
                    "all" => Reload::All,
                    "skip" => Reload::Skip,
                    "skip_rest" => Reload::SkipRest,
                    "cancel" => Reload::Cancel,
                    _ => {
                        return Err(failure(
                            "invalid_value",
                            "reload is this, all, skip, skip_rest or cancel",
                        ))
                    }
                }))
            }
            "default_text" => dlg(M::DefaultText),
            "text_styles" => dlg(M::TextStyles),
            "ok" => dlg(M::Ok),
            "cancel" => dlg(M::Cancel),
            _ => return Err(failure("invalid_value", "Unknown Multileader Style field")),
        })
    }

    /// The annotation scale question: "pick=<scale>", "dont_ask=0|1",
    /// "ok".
    fn ui_anno_scale_prompt(&mut self, req: &Value) -> Result<Message, Value> {
        use crate::ui::window::anno_scale_prompt::AnnoScaleMsg as A;
        if !self.focus_dialog(crate::app::ModalKind::AnnotationScalePrompt) {
            return Err(failure(
                "no_dialog",
                "The annotation scale question is not open",
            ));
        }
        let spec = string(req, "value")?;
        let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
        Ok(Message::AnnoScalePrompt(match key {
            "pick" => A::Pick(value.to_string()),
            "dont_ask" => A::DontAsk(value == "1"),
            "ok" => A::Ok,
            _ => return Err(failure("invalid_value", spec)),
        }))
    }

    /// The Text Style window, one step per call: "select=<name>",
    /// "context=<name>" (right click),
    /// "in_use=0|1", "set_current", "new", "name=<text>", "new_ok",
    /// "new_cancel", "notice_close", "delete", "delete_yes",
    /// "delete_no", "modified_yes", "modified_no", "rename=<old>:<new>",
    /// "font=<SHX file or TrueType family>", "big_font=<SHX file>",
    /// "toggle=backward|upside_down|vertical|annotative|orientation|
    /// use_big_font|usage_open", "height|width|oblique=<text>", "apply" or
    /// "close".
    fn ui_text_style_dialog(&mut self, req: &Value) -> Result<Message, Value> {
        use crate::ui::font_picker::{FontChoice, FontPickerEvent as F};
        use crate::ui::style::textstyle::CardMsg as C;
        if !self.focus_dialog(crate::app::ModalKind::TextStyle) {
            return Err(failure("no_dialog", "The Text Style window is not open"));
        }
        let spec = string(req, "value")?;
        let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
        const TOGGLES: &[&str] = &[
            "backward",
            "upside_down",
            "vertical",
            "annotative",
            "orientation",
            "use_big_font",
            "usage_open",
        ];
        Ok(match key {
            "select" => Message::TextStyle(TextStyleMsg::DialogSelect(value.to_string())),
            "context" => Message::TextStyle(TextStyleMsg::Context(value.to_string())),
            "in_use" => Message::TextStyle(TextStyleMsg::InUseFilter(value == "1")),
            "set_current" => Message::TextStyle(TextStyleMsg::DialogSetCurrent),
            "new" => Message::TextStyle(TextStyleMsg::DialogNew),
            "name" => Message::TextStyleCard(C::NewName(value.to_string())),
            "new_ok" => Message::TextStyleCard(C::NewOk),
            "new_cancel" => Message::TextStyleCard(C::NewCancel),
            "notice_close" => Message::TextStyleCard(C::NoticeClose),
            "delete" => Message::TextStyle(TextStyleMsg::DialogDelete),
            "delete_yes" => Message::TextStyleCard(C::DeleteAnswer(true)),
            "delete_no" => Message::TextStyleCard(C::DeleteAnswer(false)),
            "modified_yes" => Message::TextStyleCard(C::ModifiedAnswer(true)),
            "modified_no" => Message::TextStyleCard(C::ModifiedAnswer(false)),
            "rename" => {
                let (old, new) = value
                    .split_once(':')
                    .ok_or_else(|| failure("invalid_value", spec))?;
                let _ = self.update(Message::StyleRename(StyleRenameMsg::Start(
                    crate::app::StyleKind::Text,
                    old.to_string(),
                )));
                if self.style_manager.style_rename.is_some() {
                    let _ = self.update(Message::StyleRename(StyleRenameMsg::Edit(new.to_string())));
                    Message::StyleRename(StyleRenameMsg::Commit(crate::app::StyleKind::Text))
                } else {
                    Message::TextStyle(TextStyleMsg::DialogSelect(old.to_string()))
                }
            }
            "font" => Message::TextStyle(TextStyleMsg::Font(F::Pick(FontChoice::of_name(value)))),
            "big_font" => Message::TextStyle(TextStyleMsg::BigFont(F::Pick(FontChoice::Stroke(
                value.to_string(),
            )))),
            "toggle" => match TOGGLES.iter().find(|name| **name == value) {
                Some(name) => Message::TextStyle(TextStyleMsg::Toggle(name)),
                None => return Err(failure("invalid_value", spec)),
            },
            "height" | "width" | "oblique" => Message::TextStyle(TextStyleMsg::Edit {
                field: match key {
                    "height" => "height",
                    "width" => "width",
                    _ => "oblique",
                },
                value: value.to_string(),
            }),
            "apply" => Message::TextStyle(TextStyleMsg::Apply),
            "close" => Message::CloseModal,
            _ => return Err(failure("invalid_value", spec)),
        })
    }

    /// The Dimension Style window, one field per call. Manager:
    /// "select=<style>", "overrides", "filter=all|used",
    /// "hide_xrefs=0|1", "context=<style>", "rename=<style>",
    /// "rename_to=<text>", "rename_ok", "set_current", "new",
    /// "modify", "override", "compare", "delete=<style>",
    /// "delete_yes", "delete_no", "save_overrides", "discard_yes",
    /// "discard_no", "help", "close" ("overrides" also names the
    /// overrides entry in context/rename/delete). New: "name=<text>",
    /// "start=<style>", "annotative=0|1", "use_for=0..6", "continue",
    /// "create_cancel", "notice_close". Settings: "tab=0..6",
    /// "text=<field>:<value>", "set=<field>:<code>",
    /// "toggle=<field>:0|1", "color=<field>:<aci|bylayer|byblock>",
    /// "color_more=<field>", "list=<field>",
    /// "arrow=<0|1|2>:<name|other>", "linetype=<field>:<name|other>",
    /// "lineweight=<field>:<1/100 mm|-1|-2|-3>", "pick=<name>",
    /// "pick_ok", "pick_cancel", "pick_load", "load_file",
    /// "load_path=<.lin path>", "load_toggle=<linetype>", "load_ok",
    /// "load_cancel", "reload=this|all|skip|skip_rest|cancel",
    /// "text_styles", "ok", "cancel". Compare:
    /// "first=<style>", "second=<style|none>", "copy", "compare_close".
    fn ui_dimstyle_dialog(&mut self, req: &Value) -> Result<Message, Value> {
        if !self.focus_dialog(crate::app::ModalKind::DimStyle) {
            return Err(failure(
                "no_dialog",
                "The Dimension Style window is not open",
            ));
        }
        use crate::ui::style::dimstyle::{DsMsg as M, OTHER, OVERRIDES};
        let spec = string(req, "value")?;
        let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
        let (field, arg) = value.split_once(':').unwrap_or((value, ""));
        let known = |name: &str| -> Result<&'static str, Value> {
            DIM_STYLE_FIELDS
                .iter()
                .find(|known| **known == name)
                .copied()
                .ok_or_else(|| failure("invalid_value", "Unknown Dimension Style field"))
        };
        let other = |name: &str| {
            if name == "other" {
                OTHER.to_string()
            } else {
                name.to_string()
            }
        };
        let dlg = Message::DimStyleDlg;
        let entry = |name: &str| {
            if name == "overrides" {
                OVERRIDES.to_string()
            } else {
                name.to_string()
            }
        };
        Ok(match key {
            "select" => dlg(M::Select(value.to_string())),
            "overrides" => dlg(M::SelectOverrides),
            "filter" => dlg(M::ListFilter(value == "used")),
            "hide_xrefs" => dlg(M::HideXrefs(value == "1")),
            "context" => dlg(M::Context(Some(entry(value)))),
            "rename" => dlg(M::RenameStart(entry(value))),
            "rename_to" => dlg(M::RenameInput(value.to_string())),
            "rename_ok" => dlg(M::RenameCommit),
            "set_current" => dlg(M::SetCurrent),
            "new" => dlg(M::New),
            "modify" => dlg(M::Modify),
            "override" => dlg(M::Override),
            "compare" => dlg(M::Compare),
            "delete" => dlg(M::Delete(entry(value))),
            "delete_yes" => dlg(M::DeleteAnswer(true)),
            "delete_no" => dlg(M::DeleteAnswer(false)),
            "save_overrides" => dlg(M::SaveOverrides),
            "reload" => {
                use crate::ui::style::mleaderstyle::Reload;
                dlg(M::ReloadAnswer(match value {
                    "this" => Reload::This,
                    "all" => Reload::All,
                    "skip" => Reload::Skip,
                    "skip_rest" => Reload::SkipRest,
                    "cancel" => Reload::Cancel,
                    _ => {
                        return Err(failure(
                            "invalid_value",
                            "reload is this, all, skip, skip_rest or cancel",
                        ))
                    }
                }))
            }
            "discard_yes" => dlg(M::DiscardAnswer(true)),
            "discard_no" => dlg(M::DiscardAnswer(false)),
            "help" => dlg(M::Help),
            "close" => Message::CloseModal,
            "name" => dlg(M::CreateName(value.to_string())),
            "start" => dlg(M::CreateStart(value.to_string())),
            "annotative" => dlg(M::CreateAnnotative(value == "1")),
            "use_for" => dlg(M::CreateUse(value.parse().unwrap_or(0))),
            "continue" => dlg(M::CreateContinue),
            "create_cancel" => dlg(M::CreateCancel),
            "notice_close" => dlg(M::NoticeClose),
            "tab" => dlg(M::Tab(value.parse().unwrap_or(0))),
            "text" => dlg(M::Text(known(field)?, arg.to_string())),
            "set" => dlg(M::Set(known(field)?, arg.to_string())),
            "toggle" => dlg(M::Toggle(known(field)?, arg == "1")),
            "color" => dlg(M::Color(
                known(field)?,
                match arg.to_ascii_lowercase().as_str() {
                    "bylayer" => document::types::Color::ByLayer,
                    "byblock" => document::types::Color::ByBlock,
                    index => document::types::Color::from_index(index.parse().unwrap_or(7)),
                },
            )),
            "color_more" => dlg(M::ColorMore(known(value)?)),
            "list" => dlg(M::OpenList(known(value)?)),
            "arrow" => dlg(M::Arrow(field.parse().unwrap_or(0), other(arg))),
            "linetype" => dlg(M::Linetype(known(field)?, other(arg))),
            "lineweight" => dlg(M::Lineweight(
                known(field)?,
                document::types::LineWeight::from_value(arg.parse().unwrap_or(-2)),
            )),
            "pick" => dlg(M::PickChoice(value.to_string())),
            "pick_ok" => dlg(M::PickOk),
            "pick_cancel" => dlg(M::PickCancel),
            "pick_load" => dlg(M::PickLoad),
            "load_file" => dlg(M::LoadFile),
            #[cfg(not(target_arch = "wasm32"))]
            "load_path" => dlg(M::LoadFileChosen(Some(
                crate::io::PickedLinetypeFile::read(std::path::Path::new(value))
                    .map_err(|error| failure("invalid_value", error.to_string()))?,
            ))),
            "load_toggle" => dlg(M::LoadToggle(value.to_string())),
            "load_ok" => dlg(M::LoadOk),
            "load_cancel" => dlg(M::LoadCancel),
            "text_styles" => dlg(M::TextStyles),
            "ok" => dlg(M::Ok),
            "cancel" => dlg(M::Cancel),
            "first" => dlg(M::CompareFirst(value.to_string())),
            "second" => dlg(M::CompareSecond(if value == "none" {
                crate::tr!("dim-style", "none-style")
            } else {
                value.to_string()
            })),
            "copy" => dlg(M::CompareCopy),
            "compare_close" => dlg(M::CompareClose),
            _ => return Err(failure("invalid_value", "Unknown Dimension Style field")),
        })
    }

    /// The Annotation Object Scale window, one field per call:
    /// "select=<scale>", "ctrl=<scale>" (adds or drops it),
    /// "shift=<scale>" (the run from the last clicked one),
    /// "common=0|1", "add", "delete", "ok" or "cancel".
    fn ui_object_scale_dialog(&mut self, req: &Value) -> Result<Message, Value> {
        if !self.focus_dialog(crate::app::ModalKind::AnnoObjectScale) {
            return Err(failure(
                "no_dialog",
                "The Annotation Object Scale window is not open",
            ));
        }
        let spec = string(req, "value")?;
        let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
        self.keys.ctrl_down = key == "ctrl";
        self.keys.shift_down = key == "shift";
        Ok(match key {
            "select" | "ctrl" | "shift" => {
                Message::AnnoObject(AnnoObjectMsg::ScaleSelect(value.to_string()))
            }
            "common" => Message::AnnoObject(AnnoObjectMsg::ScaleCommon(value == "1")),
            "add" => Message::AnnoObject(AnnoObjectMsg::ScaleAdd),
            "delete" => Message::AnnoObject(AnnoObjectMsg::ScaleDelete),
            "ok" => Message::AnnoObject(AnnoObjectMsg::ScaleOk),
            "cancel" => Message::CloseModal,
            _ => {
                return Err(failure(
                    "invalid_value",
                    "Unknown Annotation Object Scale field",
                ))
            }
        })
    }

    /// The scale list window, one field per call: "select=<scale>",
    /// "ctrl=<scale>", "shift=<scale>", "add", "edit", "name=<text>",
    /// "paper=<n>", "drawing=<n>", "apply", "back" (closes the card),
    /// "delete", "delete_yes", "delete_no", "up", "down",
    /// "reset=metric|imperial|both|cancel", "ok" or "cancel".
    fn ui_scale_list_dialog(&mut self, req: &Value) -> Result<Message, Value> {
        if !self.focus_dialog(crate::app::ModalKind::ScaleManager) {
            return Err(failure("no_dialog", "The scale list window is not open"));
        }
        let spec = string(req, "value")?;
        let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
        self.keys.ctrl_down = key == "ctrl";
        self.keys.shift_down = key == "shift";
        Ok(match key {
            "select" | "ctrl" | "shift" => Message::ScaleManager(ScaleManagerMsg::Select(value.to_string())),
            "add" => Message::ScaleManager(ScaleManagerMsg::New),
            "edit" => Message::ScaleManager(ScaleManagerMsg::Edit),
            "name" => Message::ScaleRename(ScaleRenameMsg::Edit(value.to_string())),
            "paper" => Message::ScaleManager(ScaleManagerMsg::PaperBuf(value.to_string())),
            "drawing" => Message::ScaleManager(ScaleManagerMsg::DrawingBuf(value.to_string())),
            "apply" => Message::ScaleRename(ScaleRenameMsg::Commit),
            "back" => Message::ScaleManager(ScaleManagerMsg::EditCancel),
            "delete" => Message::ScaleManager(ScaleManagerMsg::Delete),
            "delete_yes" => Message::ScaleManager(ScaleManagerMsg::DeleteChoice(true)),
            "delete_no" => Message::ScaleManager(ScaleManagerMsg::DeleteChoice(false)),
            "up" => Message::ScaleManager(ScaleManagerMsg::Move(-1)),
            "down" => Message::ScaleManager(ScaleManagerMsg::Move(1)),
            "reset" => match value {
                "" => Message::ScaleManager(ScaleManagerMsg::Reset),
                "metric" => Message::ScaleManager(ScaleManagerMsg::ResetChoice(0)),
                "imperial" => Message::ScaleManager(ScaleManagerMsg::ResetChoice(1)),
                "both" => Message::ScaleManager(ScaleManagerMsg::ResetChoice(2)),
                "cancel" => Message::ScaleManager(ScaleManagerMsg::ResetChoice(3)),
                _ => return Err(failure("invalid_value", spec)),
            },
            "ok" => Message::ScaleManager(ScaleManagerMsg::Ok),
            "cancel" => Message::CloseModal,
            _ => return Err(failure("invalid_value", "Unknown scale list field")),
        })
    }
}
