//! Table, field, data extraction and data link dialogs.

use super::*;
use crate::ui::messages::TableMsg;
use crate::ui::style::tablestyle::TableStyleMsg;
use crate::ui::window::annotation_data::DataExtractionMsg;
use crate::ui::window::annotation_data::DataLinkMsg;

impl OpenCADStudio {
    /// The step of the action `name`, or `None` when it is not one of these.
    pub(super) fn ui_tables_action(&mut self, name: &str, req: &Value) -> Result<Option<UiStep>, Value> {
        let msg = match name {
            // Tab / Shift+Tab in a table cell editor: value "next" or "prev".
            "table_cell_tab" => match req["value"].as_str() {
                Some("prev") => Message::CommandLine(CommandLineMsg::DynTabPrev),
                _ => Message::CommandLine(CommandLineMsg::DynTabNext),
            },
            "table_style_dialog" => self.ui_table_style_dialog(req)?,
            "table_insert_dialog" => self.ui_table_insert_dialog(req)?,
            "field_dialog" => self.ui_field_dialog(req)?,
            "table_cell_dialog" => self.ui_table_cell_dialog(req)?,
            "table_cell_warning" => self.ui_table_cell_warning(req)?,
            "table_cell_entry" => self.ui_table_cell_entry(req)?,
            "data_extraction" => self.ui_data_extraction(req)?,
            "data_link_manager" => self.ui_data_link_manager(req)?,
            "extraction_outdated" => self.ui_extraction_outdated(req)?,
            _ => return Ok(None),
        };
        Ok(Some(UiStep::Send(Box::new(msg))))
    }

    fn ui_table_style_dialog(&mut self, req: &Value) -> Result<Message, Value> {
        // value: "open", "select=<style>", "tab=<0-3>", "cell=<name>",
        // "<field>=<value>" (cell fields), "flow=<Down|Up>",
        // "description=<text>", "template_pick", "template_remove",
        // "apply", "close"; New Cell Style: "cell_new",
        // "cell_new_name=<n>", "cell_new_start=<cell>", "cell_new_ok",
        // "cell_new_cancel", "notice_close"; Manage Cell Styles:
        // "manage", "manage_select=<cell>", "manage_new",
        // "manage_rename=<n>", "manage_delete", "manage_delete_yes",
        // "manage_delete_no", "manage_ok", "manage_cancel"; "format"
        // and "text_styles" ("…"); Borders: "border_lw=<-2|-1|n>",
        // "border_linetype=<handle hex|0|other>",
        // "border_color=<aci|r,g,b>", "border_double=0|1",
        // "border_spacing=<n>", "border_apply=<0-7>" (All, Outside,
        // Inside, Bottom, Left, Top, Right, None); Select Linetype:
        // "linetype_pick=<name>", "linetype_ok", "linetype_cancel",
        // "linetype_load", "load_toggle=<name>", "load_ok",
        // "load_cancel", "reload=this|all|skip|skip_rest|cancel".
        use crate::ui::style::tablestyle::TsCellMsg as C;
        let value = string(req, "value")?;
        let (key, v) = value.split_once('=').unwrap_or((value, ""));
        if key != "open" && !self.focus_dialog(crate::app::ModalKind::TableStyle) {
            return Err(failure("no_dialog", "The Table Style dialog is not open"));
        }
        let cell = |field: &'static str| Message::TableStyle(TableStyleMsg::CellEdit {
            field,
            value: v.to_string(),
        });
        let cells = Message::TableStyleCells;
        Ok(match key {
            "open" => Message::TableStyle(TableStyleMsg::DialogOpen),
            "select" => Message::TableStyle(TableStyleMsg::DialogSelect(v.to_string())),
            "tab" => Message::TableStyle(TableStyleMsg::DialogTab(v.parse().unwrap_or(0))),
            "cell" => Message::TableStyle(TableStyleMsg::CellSelect(v.to_string())),
            "flow" => Message::TableStyle(TableStyleMsg::SetFlow(v.to_string())),
            "description" => Message::TableStyle(TableStyleMsg::Edit {
                field: "description",
                value: v.to_string(),
            }),
            "template_pick" => Message::TableStyle(TableStyleMsg::TemplatePick),
            "template_remove" => Message::TableStyle(TableStyleMsg::TemplateRemove),
            "apply" => Message::TableStyle(TableStyleMsg::Apply),
            "close" => Message::TableStyle(TableStyleMsg::DialogClose),
            "height" => cell("height"),
            "angle" => cell("angle"),
            "hmargin" => cell("hmargin"),
            "vmargin" => cell("vmargin"),
            "align" => cell("align"),
            "class" => cell("class"),
            "datatype" => cell("datatype"),
            "textstyle" => cell("textstyle"),
            "textcolor" => cell("textcolor"),
            "fillcolor" => cell("fillcolor"),
            "merge" => cell("merge"),
            "cell_new" => cells(C::CreateOpen),
            "cell_new_name" => cells(C::CreateName(v.to_string())),
            "cell_new_start" => cells(C::CreateStart(v.to_string())),
            "cell_new_ok" => cells(C::CreateOk),
            "cell_new_cancel" => cells(C::CreateCancel),
            "notice_close" => cells(C::NoticeClose),
            "manage" => cells(C::ManageOpen),
            "manage_select" => cells(C::ManageSelect(v.to_string())),
            "manage_new" => cells(C::ManageNew),
            "manage_rename" => {
                let _ = self.update(cells(C::RenameStart));
                let _ = self.update(cells(C::RenameText(v.to_string())));
                cells(C::RenameCommit)
            }
            "manage_delete" => cells(C::DeleteAsk),
            "manage_delete_yes" => cells(C::DeleteAnswer(true)),
            "manage_delete_no" => cells(C::DeleteAnswer(false)),
            "manage_ok" => cells(C::ManageOk),
            "manage_cancel" => cells(C::ManageCancel),
            "format" => cells(C::FormatOpen),
            "text_styles" => cells(C::TextStyles),
            "border_lw" => cells(C::BorderLineweight(v.to_string())),
            "border_linetype" => cells(C::BorderLinetype(v.to_string())),
            "border_color" => match crate::ui::style::tablestyle::parse_color_code(v) {
                Some(color) => cells(C::BorderColor(color)),
                None => return Err(failure("invalid_value", "Unknown color")),
            },
            "border_double" => cells(C::BorderDouble(v == "1")),
            "border_spacing" => cells(C::BorderSpacing(v.to_string())),
            "border_apply" => cells(C::BorderApply(v.parse().unwrap_or(0))),
            "linetype_pick" => cells(C::LinetypePick(v.to_string())),
            "linetype_ok" => cells(C::LinetypeOk),
            "linetype_cancel" => cells(C::LinetypeCancel),
            "linetype_load" => cells(C::LinetypeLoad),
            "load_toggle" => cells(C::LoadToggle(v.to_string())),
            "load_ok" => cells(C::LoadOk),
            "load_cancel" => cells(C::LoadCancel),
            "reload" => {
                use crate::ui::style::mleaderstyle::Reload;
                cells(C::ReloadAnswer(match v {
                    "this" => Reload::This,
                    "all" => Reload::All,
                    "skip" => Reload::Skip,
                    "skip_rest" => Reload::SkipRest,
                    _ => Reload::Cancel,
                }))
            }
            _ => return Err(failure("invalid_value", "Unknown Table Style field")),
        })
    }

    /// The open Insert Table dialog: `style=…`, `columns=…`, `rows=…`,
    /// `width=…`, `lines=…`, `window=0|1`, `columns_fixed=0|1`,
    /// `rows_fixed=0|1`, `preview=0|1`, `styles` (the Table Style
    /// button), `ok`.
    fn ui_table_insert_dialog(&mut self, req: &Value) -> Result<Message, Value> {
        use crate::ui::window::annotation_data::{TableInsertField as F, TableInsertion};
        if !self.focus_dialog(crate::app::ModalKind::InsertTable) {
            return Err(failure("no_dialog", "The Insert Table dialog is not open"));
        }
        let value = string(req, "value")?;
        let (key, v) = value.split_once('=').unwrap_or((value, ""));
        let on = v == "1";
        Ok(match key {
            "style" => Message::Table(TableMsg::InsertStyle(v.to_string())),
            "columns" => Message::Table(TableMsg::InsertField(F::Columns(v.to_string()))),
            "rows" => Message::Table(TableMsg::InsertField(F::DataRows(v.to_string()))),
            "width" => Message::Table(TableMsg::InsertField(F::ColumnWidth(v.to_string()))),
            "lines" => Message::Table(TableMsg::InsertField(F::RowHeight(v.to_string()))),
            "window" => Message::Table(TableMsg::InsertField(F::Insertion(if on {
                TableInsertion::Window
            } else {
                TableInsertion::Point
            }))),
            "columns_fixed" => Message::Table(TableMsg::InsertField(F::ColumnsFixed(on))),
            "rows_fixed" => Message::Table(TableMsg::InsertField(F::RowsFixed(on))),
            "preview" => Message::Table(TableMsg::InsertField(F::Preview(on))),
            "first_row" => Message::Table(TableMsg::InsertField(F::FirstRowStyle(v.to_string()))),
            "second_row" => Message::Table(TableMsg::InsertField(F::SecondRowStyle(v.to_string()))),
            "other_rows" => Message::Table(TableMsg::InsertField(F::OtherRowStyle(v.to_string()))),
            "extra_rows" => Message::Table(TableMsg::InsertField(F::ExtraRows(v.to_string()))),
            "extra_columns" => Message::Table(TableMsg::InsertField(F::ExtraColumns(v.to_string()))),
            // "keep=<option index>:<0|1>", the -TABLE Options order.
            "keep" => {
                let (index, state) = v.split_once(':').unwrap_or((v, "1"));
                Message::Table(TableMsg::InsertField(F::TemplateOption(
                    index.parse().unwrap_or(0),
                    state == "1",
                )))
            }
            "styles" => Message::Table(TableMsg::InsertManageStyles),
            "ok" => Message::Table(TableMsg::InsertApply),
            _ => return Err(failure("invalid_value", "Unknown Insert Table field")),
        })
    }

    /// One field of the open Field dialog: `category=<index>`, `name=Date`,
    /// `date=yyyy-MM-dd`, `case=0..4`, `file=1|2|3`, `ext=0|1`, `size=0..2`,
    /// `sysvar=dimscale`, `diesel=…`, `named_type=<index>`, `named=<index>`,
    /// `prop=Area`, `select_object`, `formula=(1+2)*3`, `formula_format=<index>`,
    /// `precision=<index>`, `link_text=…`, `link_url=…`, `plot_scale=<index>`.
    fn ui_field_dialog(&mut self, req: &Value) -> Result<Message, Value> {
        use crate::ui::window::field_dialog::{self as fd, FieldDialogMsg as F};
        let value = string(req, "value")?;
        let (key, v) = value.split_once('=').unwrap_or((value, ""));
        // The dialog indexes its lists with these, so one out of range
        // would panic while it draws.
        let index = |len: usize| {
            v.parse::<usize>()
                .ok()
                .filter(|i| *i < len)
                .ok_or_else(|| failure("invalid_value", "index out of range"))
        };
        let named_len = self
            .field_dialogs.field_dialog
            .as_ref()
            .map_or(0, |d| d.named_names.len());
        let known = |list: &[&'static str]| {
            list.iter()
                .copied()
                .find(|n| n.eq_ignore_ascii_case(v))
                .ok_or_else(|| failure("invalid_value", "unknown name"))
        };
        Ok(Message::FieldDialog(match key {
            "category" => F::Category(index(fd::CATEGORIES.len())?),
            "name" => F::Name(known(&fd::fields_of(0))?),
            "date" => F::DateFormat(v.into()),
            "case" => F::TextCase(index(fd::TEXT_CASES.len())?),
            "file" => F::FileParts(
                v.parse::<u8>()
                    .map_err(|_| failure("invalid_value", "1|2|3"))?,
            ),
            "ext" => F::FileExtension(v == "1"),
            "size" => F::SizeUnit(index(fd::SIZE_UNITS.len())?),
            "sysvar" => F::SysVar(v.into()),
            "diesel" => F::Diesel(v.into()),
            "named_type" => F::NamedType(index(fd::NAMED_TYPES.len())?),
            "named" => F::Named(index(named_len)?),
            "prop" => F::ObjectProp(known(&[
                "Area",
                "Center",
                "Circumference",
                "Diameter",
                "EndPoint",
                "Length",
                "Radius",
                "StartPoint",
            ])?),
            "select_object" => F::SelectObject,
            "formula" => F::Formula(v.into()),
            "formula_format" => {
                F::FormulaFormat(index(document::fields::FORMULA_FORMATS.len())?)
            }
            "precision" => F::FormulaPrecision(index(fd::FORMULA_PRECISIONS.len())?),
            "link_text" => F::HyperlinkText(v.into()),
            "link_url" => F::HyperlinkUrl(v.into()),
            "plot_scale" => {
                F::PlotScale(index(document::fields::PLOT_SCALE_FORMATS.len())?)
            }
            "count" => F::CountExpression(v.into()),
            "show_instances" => F::ShowCountInstances,
            "ss_custom" => F::SsCustom(v.into()),
            "ss_set" => F::SsSet(v.parse().map_err(|_| failure("invalid_value", "index"))?),
            "ss_dst" => F::SsPicked(Some(std::path::PathBuf::from(v))),
            "ss_node" => {
                let state = self
                    .field_dialogs.field_dialog
                    .as_ref()
                    .ok_or_else(|| failure("invalid_state", "No Field dialog"))?;
                let db = state
                    .ss_sets
                    .get(state.ss_set)
                    .ok_or_else(|| failure("invalid_state", "No sheet set"))?;
                let views = state.name == "SheetView";
                let id = fd::nav_nodes(db, views)
                    .into_iter()
                    .find(|(_, id, label, _)| label == v || id == v)
                    .map(|(_, id, _, _)| id)
                    .ok_or_else(|| failure("invalid_value", "No such node"))?;
                F::SsNode(id)
            }
            "ss_prop" => F::SsProp(v.into()),
            "ss_href" => F::SsHref(v == "1"),
            "ss_placeholder" => F::SsPlaceholder(index(fd::PLACEHOLDER_TYPES.len())?),
            "ss_scale" => {
                F::SsScaleFormat(index(document::fields::PLOT_SCALE_FORMATS.len())?)
            }
            "placeholder" => F::PlaceholderProperty(index(
                document::fields::BLOCK_PLACEHOLDER_PROPERTIES.len()
                    + self
                        .field_dialogs
                        .field_dialog
                        .as_ref()
                        .map_or(0, |state| state.placeholder_parameters.len()),
            )?),
            "table_function" => F::TableFunction(
                ["Average", "Sum", "Count", "Cell"]
                    .into_iter()
                    .find(|f| f.eq_ignore_ascii_case(v))
                    .ok_or_else(|| failure("invalid_value", "Average|Sum|Count|Cell"))?,
            ),
            _ => return Err(failure("invalid_value", "Unknown field dialog key")),
        }))
    }

    /// The Cell Borders / Cell Contents window, one field per call:
    /// "lineweight=<name>", "linetype=<name>", "color=<name>",
    /// "double=0|1", "spacing=<n>", "edges=all|outside|inside|none|
    /// top|bottom|left|right|inside_h|inside_v", "pick=<n>", "up",
    /// "down", "delete", "layout=1|2|4", "content_spacing=<n>"; the
    /// Cell Block window: "block=<name>", "align=1..9",
    /// "scale=<n>", "autofit=0|1", "rotation=<deg>"; the Cell Data
    /// Format window: "kind=0..8", "unit=<n>", "precision=<text>",
    /// "symbol=<s>", "append=0|1", "negative=0|1", "separator=0..2",
    /// "axis=0..2", "date=<picture>", "conversion=<n>", "prefix=<s>",
    /// "suffix=<s>", "decimal=0..2", "thousands=0..3",
    /// "zero=4|8|1|2" (toggles); "ok" or "cancel".
    fn ui_table_cell_dialog(&mut self, req: &Value) -> Result<Message, Value> {
        use crate::ui::window::table_cell_dialog::{
            BorderSet as B, TableCellDialogMsg as T,
        };
        if !matches!(
            self.active_modal,
            Some(crate::app::ModalKind::TableCellBorders)
                | Some(crate::app::ModalKind::TableCellContents)
                | Some(crate::app::ModalKind::TableCellBlock)
                | Some(crate::app::ModalKind::TableCellFormat)
        ) {
            return Err(failure("no_dialog", "No table cell window is open"));
        }
        let spec = string(req, "value")?;
        let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
        let bad = || failure("invalid_value", spec);
        Ok(if key == "cancel" {
            Message::CloseModal
        } else {
            Message::TableCellDialog(match key {
                "lineweight" => T::Lineweight(value.to_string()),
                "linetype" => T::Linetype(value.to_string()),
                "color" => T::Color(value.to_string()),
                "double" => T::Double(value == "1"),
                "spacing" => T::Spacing(value.to_string()),
                "edges" => T::Edges(match value {
                    "all" => B::All,
                    "outside" => B::Outside,
                    "inside" => B::Inside,
                    "none" => B::None,
                    "top" => B::Top,
                    "bottom" => B::Bottom,
                    "left" => B::Left,
                    "right" => B::Right,
                    "inside_h" => B::InsideHorizontal,
                    "inside_v" => B::InsideVertical,
                    _ => return Err(bad()),
                }),
                "pick" => T::Pick(value.parse().map_err(|_| bad())?),
                "up" => T::Up,
                "down" => T::Down,
                "delete" => T::Delete,
                "layout" => T::Layout(value.parse().map_err(|_| bad())?),
                "content_spacing" => T::ContentSpacing(value.to_string()),
                "block" => T::BlockName(value.to_string()),
                "align" => T::Align(value.parse().map_err(|_| bad())?),
                "scale" => T::BlockScale(value.to_string()),
                "autofit" => T::AutoFit(value == "1"),
                "rotation" => T::BlockRotation(value.to_string()),
                "kind" => T::FormatKind(value.parse().map_err(|_| bad())?),
                "unit" => T::FormatUnit(value.parse().map_err(|_| bad())?),
                "precision" => T::Precision(value.to_string()),
                "symbol" => T::Symbol(value.to_string()),
                "append" => T::Append(value == "1"),
                "negative" => T::Negative(value == "1"),
                "separator" => T::Separator(value.parse().map_err(|_| bad())?),
                "axis" => T::Axis(value.parse().map_err(|_| bad())?),
                "date" => T::DateFormat(value.to_string()),
                "conversion" => T::Conversion(value.to_string()),
                "prefix" => T::Prefix(value.to_string()),
                "suffix" => T::Suffix(value.to_string()),
                "decimal" => T::DecimalSeparator(value.parse().map_err(|_| bad())?),
                "thousands" => T::ThousandsSeparator(value.parse().map_err(|_| bad())?),
                "zero" => T::Zero(value.parse().map_err(|_| bad())?),
                "ok" => T::Ok,
                _ => return Err(bad()),
            })
        })
    }

    /// The invalid table cell data type warning: "ok" converts,
    /// "cancel" leaves the cells as they were.
    fn ui_table_cell_warning(&mut self, req: &Value) -> Result<Message, Value> {
        if !self.focus_dialog(crate::app::ModalKind::TableCellWarning) {
            return Err(failure(
                "no_dialog",
                "The invalid data type warning is not open",
            ));
        }
        let spec = string(req, "value")?;
        Ok(match spec {
            "ok" => Message::TableCellDialog(
                crate::ui::window::table_cell_dialog::TableCellDialogMsg::WarnOk,
            ),
            "cancel" | "close" => Message::CloseModal,
            _ => return Err(failure("invalid_value", spec)),
        })
    }

    /// A typed value that is not of the cell's data type: "type"
    /// changes the cell's type, "value" edits the value again,
    /// "cancel" drops it.
    fn ui_table_cell_entry(&mut self, req: &Value) -> Result<Message, Value> {
        if !self.focus_dialog(crate::app::ModalKind::TableCellEntry) {
            return Err(failure("no_dialog", "The cell value question is not open"));
        }
        use crate::ui::window::table_cell_dialog::TableCellDialogMsg as T;
        let spec = string(req, "value")?;
        Ok(match spec {
            "type" => Message::TableCellDialog(T::EntryType),
            "value" => Message::TableCellDialog(T::EntryValue),
            "cancel" | "close" => Message::CloseModal,
            _ => return Err(failure("invalid_value", spec)),
        })
    }

    /// The Data Extraction wizard, one step per call: "next", "back",
    /// "finish", "settings=<file.dxex>", "begin=new|template|edit",
    /// "source=drawings|selection", "object=<name>:on|off",
    /// "property=<key>:on|off", "category=<name>:on|off",
    /// "combine|count|name=on|off", "table=on|off", "file=on|off",
    /// "path=<file>", "style=<table style>", "title=<text>",
    /// "headers=on|off".
    fn ui_data_extraction(&mut self, req: &Value) -> Result<Message, Value> {
        use crate::ui::window::annotation_data::{
            DataExtractionField as F, ExtractionBegin, ExtractionSource,
        };
        if !self.focus_dialog(crate::app::ModalKind::DataExtraction) {
            return Err(failure(
                "no_dialog",
                "The Data Extraction wizard is not open",
            ));
        }
        let spec = string(req, "value")?;
        let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
        let bad = || failure("invalid_value", spec);
        let on = |v: &str| match v {
            "on" | "1" | "true" => Ok(true),
            "off" | "0" | "false" => Ok(false),
            _ => Err(bad()),
        };
        let named = value.rsplit_once(':');
        Ok(match key {
            "next" => Message::DataExtraction(DataExtractionMsg::Next),
            "back" => Message::DataExtraction(DataExtractionMsg::Back),
            "finish" => Message::DataExtraction(DataExtractionMsg::Finish),
            "settings" => Message::DataExtraction(DataExtractionMsg::Field(F::SettingsPath(value.to_string()))),
            "begin" => Message::DataExtraction(DataExtractionMsg::Field(F::Begin(match value {
                "new" => ExtractionBegin::New,
                "template" => ExtractionBegin::Template,
                "edit" => ExtractionBegin::Edit,
                _ => return Err(bad()),
            }))),
            "source" => Message::DataExtraction(DataExtractionMsg::Field(F::Source(match value {
                "drawings" => ExtractionSource::DrawingsAndFolders,
                "selection" => ExtractionSource::CurrentSelection,
                _ => return Err(bad()),
            }))),
            "object" => {
                let (name, state) = named.ok_or_else(bad)?;
                let index = self
                    .data_links.data_extraction
                    .objects
                    .iter()
                    .position(|item| item.name.eq_ignore_ascii_case(name))
                    .ok_or_else(bad)?;
                Message::DataExtraction(DataExtractionMsg::Field(F::Object(index, on(state)?)))
            }
            "property" => {
                let (name, state) = named.ok_or_else(bad)?;
                let index = self
                    .data_links.data_extraction
                    .properties
                    .iter()
                    .position(|item| {
                        item.key == name || item.name.eq_ignore_ascii_case(name)
                    })
                    .ok_or_else(bad)?;
                Message::DataExtraction(DataExtractionMsg::Field(F::Property(index, on(state)?)))
            }
            "category" => {
                let (name, state) = named.ok_or_else(bad)?;
                Message::DataExtraction(DataExtractionMsg::Field(F::Category(name.to_string(), on(state)?)))
            }
            "combine" => Message::DataExtraction(DataExtractionMsg::Field(F::CombineIdentical(on(value)?))),
            "count" => Message::DataExtraction(DataExtractionMsg::Field(F::ShowCount(on(value)?))),
            "name" => Message::DataExtraction(DataExtractionMsg::Field(F::ShowName(on(value)?))),
            "table" => Message::DataExtraction(DataExtractionMsg::Field(F::OutputTable(on(value)?))),
            "file" => Message::DataExtraction(DataExtractionMsg::Field(F::OutputFile(on(value)?))),
            "path" => Message::DataExtraction(DataExtractionMsg::Field(F::OutputPath(value.to_string()))),
            "style" => Message::DataExtraction(DataExtractionMsg::Field(F::TableStyle(value.to_string()))),
            "title" => Message::DataExtraction(DataExtractionMsg::Field(F::TableTitle(value.to_string()))),
            "headers" => Message::DataExtraction(DataExtractionMsg::Field(F::PropertyHeaders(on(value)?))),
            _ => return Err(bad()),
        })
    }

    /// The Data Link Manager, one step per call: "new", "name=<text>",
    /// "path=<file>" (as the file picker sets it), "sheet=<name>",
    /// "range=entire|named|cell", "cells=<A1:C4 or name>",
    /// "write=on|off", "insert_after=on|off", "save", "cancel_edit",
    /// "select=<link name>", "edit", "delete", "insert" or "close".
    fn ui_data_link_manager(&mut self, req: &Value) -> Result<Message, Value> {
        use crate::ui::window::annotation_data::{DataLinkField as F, LinkRange};
        if !self.focus_dialog(crate::app::ModalKind::DataLinkManager) {
            return Err(failure("no_dialog", "The Data Link Manager is not open"));
        }
        let spec = string(req, "value")?;
        let (key, value) = spec.split_once('=').unwrap_or((spec, ""));
        let bad = || failure("invalid_value", spec);
        let on = |v: &str| match v {
            "on" | "1" | "true" => Ok(true),
            "off" | "0" | "false" => Ok(false),
            _ => Err(bad()),
        };
        Ok(match key {
            "new" => Message::DataLink(DataLinkMsg::New),
            "name" => Message::DataLink(DataLinkMsg::Field(F::Name(value.to_string()))),
            "path" => Message::DataLink(DataLinkMsg::BrowseResult(Some(value.into()))),
            "sheet" => Message::DataLink(DataLinkMsg::Field(F::Sheet(value.to_string()))),
            "range" => Message::DataLink(DataLinkMsg::Field(F::RangeKind(match value {
                "entire" => LinkRange::EntireSheet,
                "named" => LinkRange::NamedRange,
                "cell" => LinkRange::CellRange,
                _ => return Err(bad()),
            }))),
            "cells" => Message::DataLink(DataLinkMsg::Field(F::Range(value.to_string()))),
            "write" => {
                self.data_links.data_link_manager.more_options = true;
                Message::DataLink(DataLinkMsg::Field(F::AllowWrite(on(value)?)))
            }
            "insert_after" => Message::DataLink(DataLinkMsg::Field(F::InsertTable(on(value)?))),
            "save" => Message::DataLink(DataLinkMsg::Save),
            "cancel_edit" => Message::DataLink(DataLinkMsg::EditCancel),
            "select" => Message::DataLink(DataLinkMsg::Select(
                self.data_links.data_link_manager
                    .links
                    .iter()
                    .find(|link| link.name.eq_ignore_ascii_case(value))
                    .map(|link| link.handle)
                    .ok_or_else(bad)?,
            )),
            "edit" => Message::DataLink(DataLinkMsg::Edit),
            "delete" => Message::DataLink(DataLinkMsg::Delete),
            "insert" => Message::DataLink(DataLinkMsg::Insert),
            "close" => Message::DataLink(DataLinkMsg::Close),
            _ => return Err(bad()),
        })
    }

    /// The outdated extraction table window: "update", "update_all",
    /// "skip", "skip_all" or "close".
    fn ui_extraction_outdated(&mut self, req: &Value) -> Result<Message, Value> {
        use crate::ui::window::extraction_outdated::OutdatedChoice as C;
        if !self.focus_dialog(crate::app::ModalKind::ExtractionOutdated) {
            return Err(failure(
                "no_dialog",
                "The outdated extraction table window is not open",
            ));
        }
        let spec = string(req, "value")?;
        Ok(match spec {
            "update" => Message::DataExtraction(DataExtractionMsg::ExtractionOutdated(C::Update)),
            "update_all" => Message::DataExtraction(DataExtractionMsg::ExtractionOutdated(C::UpdateAll)),
            "skip" => Message::DataExtraction(DataExtractionMsg::ExtractionOutdated(C::Skip)),
            "skip_all" => Message::DataExtraction(DataExtractionMsg::ExtractionOutdated(C::SkipAll)),
            "close" => Message::CloseModal,
            _ => return Err(failure("invalid_value", spec)),
        })
    }
}
