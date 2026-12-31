//! The text editors and the windows that work on text.

use super::*;
use crate::ui::ribbon::RibbonMsg;
use crate::ui::window::hyperlink_dialog::HyperlinkMsg;

impl OpenCADStudio {
    /// The step of the action `name`, or `None` when it is not one of these.
    pub(super) fn ui_text_action(&mut self, name: &str, req: &Value) -> Result<Option<UiStep>, Value> {
        let msg = match name {
            "spell_dialog" => self.ui_spell_dialog(req)?,
            "find_replace_dialog" => return self.ui_find_replace_dialog(req).map(Some),
            "mtext_dialog" => self.ui_mtext_dialog(req)?,
            "hyperlink_dialog" => self.ui_hyperlink_dialog(req)?,
            "txt2mtxt_settings" => self.ui_txt2mtxt_settings(req)?,
            "mtext_insert" => {
                if self.mtext_editor.is_none() {
                    return Err(failure("editor_closed", "MText editor is closed"));
                }
                Message::MText(MTextMsg::Insert(string(req, "value")?.into()))
            }
            "mtext_commit" => Message::MText(MTextMsg::Ok),
            "mtext_cancel" => Message::MText(MTextMsg::Cancel),
            "text_input" => Message::TextInline(TextInlineMsg::Input(string(req, "value")?.into())),
            "text_commit" => Message::TextInline(TextInlineMsg::Ok),
            _ => return Ok(None),
        };
        Ok(Some(UiStep::Send(Box::new(msg))))
    }

    /// The Check Spelling window, one step per call:
    /// "scope=drawing|space|selection", "start", "replacement=<text>",
    /// "change", "change_all", "ignore", "ignore_all", "add", "undo",
    /// "language=<name>", "settings", "option=<n>,0|1" (0 dimension
    /// text … 7 punctuation) or "close".
    fn ui_spell_dialog(&mut self, req: &Value) -> Result<Message, Value> {
        use crate::ui::window::spell_dialog::{SpellMsg as S, SpellScope, SpellSetting};
        if !self.focus_dialog(crate::app::ModalKind::Spell) {
            return Err(failure(
                "no_dialog",
                "The Check Spelling window is not open",
            ));
        }
        let spec = string(req, "value")?;
        let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
        let message = match key {
            "close" => S::Help,
            "scope" => S::Scope(match value {
                "space" => SpellScope::Space,
                "selection" => SpellScope::Selection,
                _ => SpellScope::Drawing,
            }),
            "start" => S::Start,
            "replacement" => S::Replacement(value.to_string()),
            "change" => S::Change,
            "change_all" => S::ChangeAll,
            "ignore" => S::Ignore,
            "ignore_all" => S::IgnoreAll,
            "add" => S::AddWord,
            "undo" => S::Undo,
            "language" => S::Language(value.to_string()),
            "settings" => S::ToggleSettings,
            "option" => {
                let (n, on) = value.split_once(',').unwrap_or((value, "1"));
                let setting = match n {
                    "0" => SpellSetting::Dimensions,
                    "1" => SpellSetting::Attributes,
                    "2" => SpellSetting::Xrefs,
                    "3" => SpellSetting::IgnoreCapitalized,
                    "4" => SpellSetting::IgnoreMixed,
                    "5" => SpellSetting::IgnoreUpper,
                    "6" => SpellSetting::IgnoreNumbers,
                    _ => SpellSetting::IgnorePunctuation,
                };
                S::Setting(setting, on != "0")
            }
            _ => return Err(failure("invalid_value", spec)),
        };
        Ok(if key == "close" {
            Message::CloseModal
        } else {
            Message::Spell(message)
        })
    }

    /// The Find and Replace window, one step per call: "search=<text>",
    /// "replace=<text>", "scope=drawing|space|selection", "select",
    /// "list=0|1", "more=0|1", "option=<name>,0|1" (match_case,
    /// whole_words, wildcards, xrefs, blocks, ignore_hidden,
    /// diacritics, half_full, attributes, dimensions, texts, tables,
    /// link_texts, links), "find", "replace_one", "replace_all",
    /// "row=<n>[,ctrl|,shift]", "zoom", "select_row", "select_all", "ok", "help",
    /// "answer=keep|unlock|skip_locked|all_blocks|this_block|
    /// skip_block|this_xref|all_xrefs|skip_xref|cancel", "done", or
    /// "ribbon=<text>" (the ribbon's Find text box).
    fn ui_find_replace_dialog(&mut self, req: &Value) -> Result<UiStep, Value> {
        use crate::ui::window::find_replace::{FindAnswer as A, FindMsg as F, FindOpt, FindScope};
        // "ribbon=<text>": the ribbon's Find text box, which opens
        // the window itself.
        if let Some(text) = string(req, "value")?.strip_prefix("ribbon=") {
            self.ribbon.text_find = text.to_string();
            return Ok(UiStep::Done(iced::Task::done(Message::Ribbon(RibbonMsg::TextFindSubmit))));
        }
        if !self.focus_dialog(crate::app::ModalKind::FindReplace) {
            return Err(failure("no_dialog", "The Find and Replace window is not open"));
        }
        let spec = string(req, "value")?;
        let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
        let on = value != "0";
        let message = match key {
            "search" => F::Search(value.to_string()),
            "replace" => F::Replacement(value.to_string()),
            "scope" => F::Scope(match value {
                "space" => FindScope::Space,
                "selection" => FindScope::Selection,
                _ => FindScope::Drawing,
            }),
            "select" => F::SelectObjects,
            "list" => F::ListResults(on),
            // The options always show; scripts may still ask for them.
            "more" => return Ok(UiStep::Done(iced::Task::none())),
            "option" => {
                let (name, state) = value.split_once(',').unwrap_or((value, "1"));
                let opt = FindOpt::ALL
                    .into_iter()
                    .find(|o| o.key() == name)
                    .ok_or_else(|| failure("invalid_value", spec))?;
                F::Option(opt, state != "0")
            }
            "find" => F::Find,
            "replace_one" => F::Replace,
            "replace_all" => F::ReplaceAll,
            "row" => {
                let (n, held) = value.split_once(',').unwrap_or((value, ""));
                let n = n.parse().map_err(|_| failure("invalid_value", spec))?;
                F::Row(n, Some((held == "ctrl", held == "shift")))
            }
            "zoom" => F::ZoomToResult,
            "select_row" => F::SelectHighlighted,
            "select_all" => F::SelectAll,
            "ok" => F::Dismiss,
            "help" => F::Help,
            "done" => F::Done,
            "answer" => F::Answer(match value {
                "keep" => A::KeepLocked,
                "unlock" => A::Unlock,
                "skip_locked" => A::SkipLocked,
                "all_blocks" => A::AllBlocks,
                "this_block" => A::ThisBlock,
                "skip_block" => A::SkipBlock,
                "this_xref" => A::ThisXref,
                "all_xrefs" => A::AllXrefs,
                "skip_xref" => A::SkipXref,
                _ => A::Cancel,
            }),
            _ => return Err(failure("invalid_value", spec)),
        };
        Ok(UiStep::Send(Box::new(Message::Find(message))))
    }

    /// A window of the Text Editor tab, one step per call:
    /// "first=<n>", "hanging=<n>", "right=<n>", "tab=<kind>:<n>"
    /// (left, center, right, decimal), "align=<l|c|r|j|d>",
    /// "before=<n>", "after=<n>", "line=<exactly|atleast|multiple>:<n>",
    /// "columns=<auto|manual|static|none>", "number=<n>",
    /// "height=<n>", "width=<n>", "gutter=<n>", "mask=0|1",
    /// "factor=<n>", "background=0|1", "color=<1..7>", "find=<text>",
    /// "replace=<text>", "match_case=0|1", "whole=0|1", "wild=0|1",
    /// "diacritics=0|1", "half_full=0|1", "notice_ok", "next",
    /// "replace_one", "replace_all", "ok", "cancel".
    /// Character set "charset=<code>"; style question "style_always=0|1",
    /// "style_yes", "style_no"; lists question "lists_always=0|1",
    /// "lists_continue"; dictionaries "dict_language=<tag>",
    /// "dict_source=<n>|none", "dict_word=<text>", "dict_add",
    /// "dict_select=<n>", "dict_delete", "dict_manage=0|1",
    /// "dict_file=<path>" (adds a file), "dict_new=<path>",
    /// "dict_remove"; spelling "spell_option=<capitalized|mixed|upper|
    /// numbers|punctuation>:0|1"; "highlight=<r>,<g>,<b>",
    /// "highlight_theme"; stack "stack_upper=<text>",
    /// "stack_lower=<text>", "stack_style=h|d|t|dec",
    /// "stack_position=top|center|bottom", "stack_size=<n>%",
    /// "stack_defaults=save|restore", "autostack_open";
    /// AutoStack "auto_enabled=0|1", "auto_diagonal=0|1",
    /// "auto_trim=0|1", "auto_back". "import=<path>" puts a .txt or
    /// .rtf file in at the caret and "select=<from>,<to>" makes a
    /// pointer selection (Match takes it); no window is needed for
    /// either.
    fn ui_mtext_dialog(&mut self, req: &Value) -> Result<Message, Value> {
        let spec = string(req, "value")?;
        if let Some(path) = spec.strip_prefix("import=") {
            if self.mtext_editor.is_none() {
                return Err(failure("no_editor", "No multiline text is edited"));
            }
            Ok(Message::MText(MTextMsg::Import(path.to_string())))
        } else if let Some(range) = spec.strip_prefix("select=") {
            if self.mtext_editor.is_none() {
                return Err(failure("no_editor", "No multiline text is edited"));
            }
            let (from, to) = range
                .split_once(',')
                .and_then(|(a, b)| Some((a.trim().parse().ok()?, b.trim().parse().ok()?)))
                .ok_or_else(|| failure("invalid_value", spec))?;
            let _ = self.update(Message::MText(MTextMsg::SelStart(from)));
            let _ = self.update(Message::MText(MTextMsg::SelTo(to)));
            Ok(Message::MText(MTextMsg::SelEnd))
        } else {
            self.ui_mtext_window(spec)
        }
    }

    /// The Text Editor tab's open window takes `spec`, `key=value`.
    fn ui_mtext_window(&mut self, spec: &str) -> Result<Message, Value> {
        use crate::ui::window::mtext_dialogs::{ColumnKind, MTextDialogMsg as D};
        use crate::ui::window::mtext_tool_dialogs::{StackPosition, StackStyle};
        if !self.focus_dialog(crate::app::ModalKind::MTextDialog) {
            return Err(failure("no_dialog", "No Text Editor window is open"));
        }
        let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
        let on = value == "1";
        let invalid = || failure("invalid_value", spec);
        let step = |app: &mut Self, message: D| {
            let _ = app.update(Message::MTextDialog(message));
        };
        if let Some(message) = self.mtext_paragraph_step(key, value, spec)? {
            return Ok(message);
        }
        Ok(match key {
            "columns" => Message::MTextDialog(D::ColumnKind(match value {
                "auto" => ColumnKind::DynamicAuto,
                "manual" => ColumnKind::DynamicManual,
                "static" => ColumnKind::Static,
                _ => ColumnKind::None,
            })),
            "number" => Message::MTextDialog(D::ColumnNumber(value.into())),
            "height" => Message::MTextDialog(D::ColumnHeight(value.into())),
            "width" => Message::MTextDialog(D::ColumnWidth(value.into())),
            "gutter" => Message::MTextDialog(D::ColumnGutter(value.into())),
            "mask" => Message::MTextDialog(D::MaskOn(on)),
            "factor" => Message::MTextDialog(D::MaskFactor(value.into())),
            "background" => Message::MTextDialog(D::MaskBackground(on)),
            "color" => Message::MTextDialog(D::MaskColor(document::types::Color::Index(
                value.parse().map_err(|_| invalid())?,
            ))),
            "find" => Message::MTextDialog(D::Find(value.into())),
            "replace" => Message::MTextDialog(D::Replace(value.into())),
            "match_case" => Message::MTextDialog(D::MatchCase(on)),
            "whole" => Message::MTextDialog(D::WholeWords(on)),
            "wild" => Message::MTextDialog(D::Wildcards(on)),
            "diacritics" => Message::MTextDialog(D::Diacritics(on)),
            "half_full" => Message::MTextDialog(D::HalfFull(on)),
            "notice_ok" => Message::MTextDialog(D::DismissNotice),
            "next" => Message::MTextDialog(D::FindNext),
            "replace_one" => Message::MTextDialog(D::ReplaceOne),
            "replace_all" => Message::MTextDialog(D::ReplaceAll),
            "charset" => Message::MTextDialog(D::Charset(
                value.parse().map_err(|_| invalid())?,
            )),
            "style_always" => Message::MTextDialog(D::StyleAlways(on)),
            "style_yes" => Message::MTextDialog(D::StyleYes),
            "style_no" => Message::MTextDialog(D::StyleNo),
            "lists_always" => Message::MTextDialog(D::ListsAlways(on)),
            "lists_continue" => Message::MTextDialog(D::ListsContinue),
            "dict_language" => Message::MTextDialog(D::DictLanguage(value.into())),
            "dict_source" => Message::MTextDialog(D::DictSource(value.parse().ok())),
            "dict_word" => Message::MTextDialog(D::DictWord(value.into())),
            "dict_add" => Message::MTextDialog(D::DictAdd),
            "dict_select" => Message::MTextDialog(D::DictSelect(
                value.parse().map_err(|_| invalid())?,
            )),
            "dict_delete" => Message::MTextDialog(D::DictDelete),
            "dict_manage" => Message::MTextDialog(D::DictManage(on)),
            "dict_file" => Message::MTextDialog(D::DictFilePicked(value.into(), false)),
            "dict_new" => Message::MTextDialog(D::DictFilePicked(value.into(), true)),
            "dict_remove" => Message::MTextDialog(D::DictRemoveFile),
            "dict_manage_select" => Message::MTextDialog(D::DictManageSelect(
                value.parse().map_err(|_| invalid())?,
            )),
            "spell_option" => {
                use crate::ui::window::spell_dialog::SpellSetting as S;
                let (name, state) = value.split_once(':').ok_or_else(invalid)?;
                let setting = match name {
                    "capitalized" => S::IgnoreCapitalized,
                    "mixed" => S::IgnoreMixed,
                    "upper" => S::IgnoreUpper,
                    "numbers" => S::IgnoreNumbers,
                    "punctuation" => S::IgnorePunctuation,
                    _ => return Err(invalid()),
                };
                Message::MTextDialog(D::SpellOption(setting, state == "1"))
            }
            "highlight" => {
                let parts: Vec<&str> = value.split(',').collect();
                let [r, g, b] = parts[..] else {
                    return Err(invalid());
                };
                step(self, D::HighlightR(r.into()));
                step(self, D::HighlightG(g.into()));
                Message::MTextDialog(D::HighlightB(b.into()))
            }
            "highlight_theme" => Message::MTextDialog(D::HighlightTheme),
            "stack_upper" => Message::MTextDialog(D::StackUpper(value.into())),
            "stack_lower" => Message::MTextDialog(D::StackLower(value.into())),
            "stack_style" => Message::MTextDialog(D::StackStyleSet(match value {
                "d" => StackStyle::Diagonal,
                "t" => StackStyle::Tolerance,
                "dec" => StackStyle::Decimal,
                _ => StackStyle::Horizontal,
            })),
            "stack_position" => Message::MTextDialog(D::StackPositionSet(match value {
                "top" => StackPosition::Top,
                "bottom" => StackPosition::Bottom,
                _ => StackPosition::Center,
            })),
            "stack_size" => Message::MTextDialog(D::StackSize(value.into())),
            "stack_defaults" => Message::MTextDialog(D::StackDefaults(value == "save")),
            "autostack_open" => Message::MTextDialog(D::AutoStackOpen),
            "auto_enabled" => Message::MTextDialog(D::AutoEnabled(on)),
            "auto_diagonal" => Message::MTextDialog(D::AutoDiagonal(on)),
            "auto_trim" => Message::MTextDialog(D::AutoTrim(on)),
            "auto_back" => Message::MTextDialog(D::AutoBack),
            "ok" => Message::MTextDialog(D::Ok),
            "cancel" => Message::CloseModal,
            _ => return Err(invalid()),
        })
    }

    /// The Paragraph window's fields; `None` for the key of another window.
    fn mtext_paragraph_step(
        &mut self,
        key: &str,
        value: &str,
        spec: &str,
    ) -> Result<Option<Message>, Value> {
        use crate::ui::window::mtext_dialogs::{Align, LineMode, MTextDialogMsg as D, TabKind};
        let invalid = || failure("invalid_value", spec);
        let step = |app: &mut Self, message: D| {
            let _ = app.update(Message::MTextDialog(message));
        };
        Ok(Some(match key {
            "first" => Message::MTextDialog(D::FirstLine(value.into())),
            "hanging" => Message::MTextDialog(D::Hanging(value.into())),
            "right" => Message::MTextDialog(D::Right(value.into())),
            "tab" => {
                let (kind, position) = value.split_once(':').ok_or_else(invalid)?;
                step(
                    self,
                    D::TabKind(match kind {
                        "center" => TabKind::Center,
                        "right" => TabKind::Right,
                        "decimal" => TabKind::Decimal,
                        _ => TabKind::Left,
                    }),
                );
                step(self, D::TabPosition(position.into()));
                Message::MTextDialog(D::TabAdd)
            }
            "align" => {
                step(self, D::AlignOn(true));
                Message::MTextDialog(D::Align(match value {
                    "c" => Align::Center,
                    "r" => Align::Right,
                    "j" => Align::Justified,
                    "d" => Align::Distributed,
                    _ => Align::Left,
                }))
            }
            "before" | "after" => {
                step(self, D::SpacingOn(true));
                Message::MTextDialog(if key == "before" {
                    D::Before(value.into())
                } else {
                    D::After(value.into())
                })
            }
            "line" => {
                let (mode, at) = value.split_once(':').ok_or_else(invalid)?;
                step(self, D::LineOn(true));
                step(
                    self,
                    D::LineMode(match mode {
                        "exactly" => LineMode::Exactly,
                        "atleast" => LineMode::AtLeast,
                        _ => LineMode::Multiple,
                    }),
                );
                Message::MTextDialog(D::LineAt(at.into()))
            }
            _ => return Ok(None),
        }))
    }

    /// The Insert / Edit Hyperlink window, one field per call:
    /// "address=<file, web address or file#location>", "text=<text>",
    /// "target=file|view", "view=<name>", "relative=0|1", "dwf=0|1",
    /// "browse", "ok", "remove" or "cancel".
    fn ui_hyperlink_dialog(&mut self, req: &Value) -> Result<Message, Value> {
        use crate::ui::window::hyperlink_dialog::HyperlinkMsg as H;
        if !self.focus_dialog(crate::app::ModalKind::Hyperlink) {
            return Err(failure("no_dialog", "The Hyperlink window is not open"));
        }
        let spec = string(req, "value")?;
        let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
        let flag = || match value {
            "1" => Ok(true),
            "0" => Ok(false),
            _ => Err(failure("invalid_value", spec)),
        };
        Ok(match key {
            "address" => Message::HyperlinkDialog(HyperlinkMsg::UrlChanged(value.to_string())),
            "text" => Message::HyperlinkDialog(HyperlinkMsg::DescriptionChanged(value.to_string())),
            "target" => Message::HyperlinkDialog(H::ViewTarget(value == "view")),
            "view" => Message::HyperlinkDialog(H::View(value.to_string())),
            "relative" => Message::HyperlinkDialog(H::Relative(flag()?)),
            "dwf" => Message::HyperlinkDialog(H::Dwf(flag()?)),
            "browse" => Message::HyperlinkDialog(H::Browse),
            "ok" => Message::HyperlinkDialog(HyperlinkMsg::Apply),
            "remove" => Message::HyperlinkDialog(HyperlinkMsg::Remove),
            "cancel" => Message::HyperlinkDialog(HyperlinkMsg::Cancel),
            _ => return Err(failure("invalid_value", "Unknown Hyperlink window field")),
        })
    }

    /// Text to MText Settings (TXT2MTXT SEttings): "combine=0",
    /// "order=select" / "order=top", "wrap=0", "uniform=1", "ok",
    /// "cancel".
    fn ui_txt2mtxt_settings(&mut self, req: &Value) -> Result<Message, Value> {
        use crate::ui::window::pdf_dialogs::PdfDialogMsg as M;
        if !self.focus_dialog(crate::app::ModalKind::Txt2MtxtSettings) {
            return Err(failure("no_dialog", "Text to MText Settings is not open"));
        }
        let value = string(req, "value")?;
        let (key, arg) = value.split_once('=').unwrap_or((value, ""));
        let on = arg != "0";
        Ok(match key {
            "combine" => Message::PdfDialog(M::T2mCombine(on)),
            "order" => Message::PdfDialog(M::T2mSelectOrder(arg == "select")),
            "wrap" => Message::PdfDialog(M::T2mWrap(on)),
            "uniform" => Message::PdfDialog(M::T2mUniform(on)),
            "ok" => Message::PdfDialog(M::T2mOk),
            "cancel" => Message::CloseModal,
            _ => return Err(failure("invalid_value", "Unknown setting")),
        })
    }
}
