//! The point cloud, count and blocks palettes.

use super::*;

impl OpenCADStudio {
    /// The step of the action `name`, or `None` when it is not one of these.
    pub(super) fn ui_palettes_action(&mut self, name: &str, req: &Value) -> Result<Option<UiStep>, Value> {
        let msg = match name {
            "pc_colormap" => self.ui_pc_colormap(req)?,
            "pc_section" => self.ui_pc_section(req)?,
            "pc_manager_toggle" => self.ui_pc_manager_toggle(req)?,
            "count_palette" => self.ui_count_palette(req)?,
            "pc_manager" => self.ui_pc_manager(req)?,
            "blocks_palette" => self.ui_blocks_palette(req)?,
            _ => return Ok(None),
        };
        Ok(Some(UiStep::Send(Box::new(msg))))
    }

    /// Point Cloud Color Map: one edit, "tab=elevation", "count=3",
    /// "even", "reverse", "scheme=Earth", "gradient=0", "max=90",
    /// "min=10", "interval=0.1", "extents=0", "range=2", "current=0".
    fn ui_pc_colormap(&mut self, req: &Value) -> Result<Message, Value> {
        use crate::ui::window::pdf_dialogs::{OutOfRange, PdfDialogMsg as M};
        let value = string(req, "value")?;
        let (key, arg) = value.split_once('=').unwrap_or((value, ""));
        let on = arg != "0";
        Ok(Message::PdfDialog(match key {
            "tab" => M::MapTab(arg == "elevation"),
            "scheme" => M::MapScheme(arg.into()),
            "count" => {
                M::MapCount(arg.parse().map_err(|_| failure("invalid_value", "count"))?)
            }
            "even" => M::MapEven,
            "reverse" => M::MapReverse,
            "gradient" => M::MapGradient(on),
            "max" => M::MapMax(arg.into()),
            "min" => M::MapMin(arg.into()),
            "interval" => M::MapInterval(arg.into()),
            "extents" => M::MapExtents(on),
            "range" => M::MapOutOfRange(OutOfRange(arg.parse().unwrap_or(1))),
            "current" => M::MapCurrent(on),
            "new" => M::MapNew,
            "rename" => M::MapRename,
            "name" => M::MapNameInput(arg.into()),
            "name_ok" => M::MapNameOk,
            "delete" => M::MapDelete,
            "apply" => M::MapApply,
            _ => return Err(failure("invalid_value", "Unknown color map edit")),
        }))
    }

    /// Section extraction dialog: "min=0.01", "connect=0.02", "angle=5",
    /// "points=18000", "lines=1", "perimeter=1", "preview=0", "width=0".
    fn ui_pc_section(&mut self, req: &Value) -> Result<Message, Value> {
        use crate::ui::window::pdf_dialogs::PdfDialogMsg as M;
        let value = string(req, "value")?;
        let (key, arg) = value.split_once('=').unwrap_or((value, ""));
        Ok(Message::PdfDialog(match key {
            "min" => M::SecMinLength(arg.into()),
            "connect" => M::SecConnect(arg.into()),
            "angle" => M::SecAngle(arg.into()),
            "points" => M::SecMaxPoints(arg.into()),
            "width" => M::SecWidth(arg.into()),
            "lines" => M::SecPolylines(arg == "0"),
            "perimeter" => M::SecPerimeter(arg != "0"),
            "preview" => M::SecPreview(arg != "0"),
            _ => return Err(failure("invalid_value", "Unknown section setting")),
        }))
    }

    /// Point Cloud Manager: flip a row's switch, "<handle>:<row>" with
    /// row cloud, unassigned, scans or scan:<name>.
    fn ui_pc_manager_toggle(&mut self, req: &Value) -> Result<Message, Value> {
        use crate::ui::window::pc_manager::{PcManagerMsg, Row};
        let value = string(req, "value")?;
        let parsed = value.split_once(':').and_then(|(handle, row)| {
            Some((
                document::Handle::new(u64::from_str_radix(handle, 16).ok()?),
                Row::parse(row)?,
            ))
        });
        let Some((handle, row)) = parsed else {
            return Err(failure("bad_value", "Expected <handle>:<row>"));
        };
        Ok(Message::PcManager(PcManagerMsg::Toggle(handle, row)))
    }

    /// Count palette and count mode: "search=<text>", "sort=name|count",
    /// "open=NAME", "child=NAME:<n>" (an expanded row), "menu=<review|field|
    /// layer|scale|mirror>:NAME", "create_table", "check=NAME:1",
    /// "all=1", "table_cancel", "table_insert", "back", "match=<0|1|2>:1",
    /// "details", "errors", "error=<n>", "area", "prev", "next", "select",
    /// "field", "close", "invalid_undo", "invalid_continue", "invalid_always=1".
    fn ui_count_palette(&mut self, req: &Value) -> Result<Message, Value> {
        use crate::ui::window::count_palette::{CountMsg as M, RowAction};
        let value = string(req, "value")?;
        let (key, arg) = value.split_once('=').unwrap_or((value, ""));
        let flag = |s: &str| s == "1" || s.eq_ignore_ascii_case("true");
        let bad = || failure("invalid_value", "Unknown count palette edit");
        Ok(Message::Count(match key {
            "search" => M::Search(arg.into()),
            "sort" => M::Sort(arg == "count"),
            "open" => M::Open(arg.into(), document::count::CountKey::default()),
            "child" => {
                let (name, n) = arg.rsplit_once(':').ok_or_else(bad)?;
                let n: usize = n.parse().map_err(|_| bad())?;
                let [l, s, m] = self.palettes.count_palette.expansion(name).ok_or_else(bad)?;
                let i = self.active_tab;
                let area = self.tabs[i].count.as_ref().and_then(|c| c.area.clone());
                let instances = document::count::block_instances(
                    &self.tabs[i].scene.session.document,
                    area.as_deref(),
                );
                let (k, _) = document::count::expanded_counts(&instances, name, l, s, m)
                    .into_iter()
                    .nth(n)
                    .ok_or_else(bad)?;
                M::Open(name.into(), k)
            }
            "menu" => {
                let (action, name) = arg.split_once(':').ok_or_else(bad)?;
                let action = match action {
                    "review" => RowAction::Review,
                    "field" => RowAction::Field,
                    "layer" => RowAction::Expand(0),
                    "scale" => RowAction::Expand(1),
                    "mirror" => RowAction::Expand(2),
                    _ => return Err(bad()),
                };
                M::Menu(name.into(), document::count::CountKey::default(), action)
            }
            "create_table" => M::CreateTable,
            "check" => {
                let (name, on) = arg.rsplit_once(':').unwrap_or((arg, "1"));
                M::TableCheck(name.into(), flag(on))
            }
            "all" => M::TableAll(flag(arg)),
            "table_cancel" => M::TableCancel,
            "table_insert" => M::TableInsert,
            "back" => M::Back,
            "match" => {
                let (k, on) = arg.split_once(':').unwrap_or((arg, "1"));
                M::Match(
                    k.parse::<usize>().ok().filter(|k| *k < 3).ok_or_else(bad)?,
                    flag(on),
                )
            }
            "details" => M::ToggleDetails,
            "errors" => M::ToggleErrors,
            "error" => {
                let i = self.active_tab;
                let n: usize = arg.parse().map_err(|_| bad())?;
                let mode = self.tabs[i].count.as_ref().ok_or_else(bad)?;
                M::ShowError(
                    *mode
                        .result(&self.tabs[i].scene.session.document)
                        .errors
                        .get(n)
                        .ok_or_else(bad)?,
                )
            }
            "area" => M::Area,
            "prev" => M::Prev,
            "next" => M::Next,
            "select" => M::Select,
            "field" => M::Field,
            "close" => M::Close,
            // The Invalid Area dialog.
            "invalid_undo" => M::InvalidUndo,
            "invalid_continue" => M::InvalidContinue,
            "invalid_always" => M::InvalidAlways(arg == "1"),
            _ => return Err(bad()),
        }))
    }

    /// Point Cloud Manager tree: "search=<text>", "collapse", "expand",
    /// "toggle_node=<key>" or "select=<key>"; for the views of model
    /// space "view=<number from 0>", "eye=<handle>", "align=<handle>", "only" (what is
    /// selected in the tree) and "show_all".
    fn ui_pc_manager(&mut self, req: &Value) -> Result<Message, Value> {
        use crate::ui::window::pc_manager::PcManagerMsg as M;
        let value = string(req, "value")?;
        let (key, arg) = value.split_once('=').unwrap_or((value, ""));
        Ok(Message::PcManager(match key {
            "search" => M::Search(arg.into()),
            "collapse" => M::CollapseAll,
            "expand" => M::ExpandAll,
            "toggle_node" => M::Expand(arg.into()),
            "select" => M::Select(arg.into()),
            "only" => M::OnlySelected,
            "show_all" => M::ShowAll,
            "view" => M::View(arg.parse().map_err(|_| failure("invalid_value", "Expected view=<number>"))?),
            "align" => M::Align(document::Handle::new(
                u64::from_str_radix(arg, 16).map_err(|_| failure("invalid_value", "Expected align=<handle>"))?,
            )),
            "eye" => M::Eye(document::Handle::new(
                u64::from_str_radix(arg, 16).map_err(|_| failure("invalid_value", "Expected eye=<handle>"))?,
            )),
            _ => return Err(failure("invalid_value", "Unknown point cloud manager edit")),
        }))
    }

    /// Blocks palette: "tab=recent", "search=D*", "view=2",
    /// "option=x:2", "options", "library=<dir>", "insert=<item>",
    /// "drop=<item>@x,y", "menu=<action>:<item>". An item is
    /// "current:NAME", "recent:N", "fav:N", "lib:N" or "file:<path>".
    fn ui_blocks_palette(&mut self, req: &Value) -> Result<Message, Value> {
        use crate::ui::window::block_palette::{
            BlockPaletteMsg as M, Item, MenuAction, OptionMsg, Tab, ViewMode,
        };
        let value = string(req, "value")?;
        let (key, arg) = value.split_once('=').unwrap_or((value, ""));
        let item = |app: &Self, spec: &str| -> Result<Item, Value> {
            let (kind, rest) = spec.split_once(':').unwrap_or((spec, ""));
            let index = || {
                rest.parse::<usize>()
                    .map_err(|_| failure("invalid_value", "Bad item index"))
            };
            let missing = || failure("invalid_value", "No such palette item");
            Ok(match kind {
                "current" => Item::Current(rest.to_string()),
                "recent" => Item::Ref(
                    app.block_dialogs.block_palette
                        .recent
                        .get(index()?)
                        .cloned()
                        .ok_or_else(missing)?,
                ),
                "fav" => Item::Ref(
                    app.block_dialogs.block_palette
                        .favorites
                        .get(index()?)
                        .cloned()
                        .ok_or_else(missing)?,
                ),
                "lib" => {
                    let e = app
                        .block_dialogs.block_palette
                        .library_entries
                        .get(index()?)
                        .ok_or_else(missing)?;
                    if e.folder {
                        Item::Folder(e.path.clone())
                    } else {
                        Item::File(e.path.clone())
                    }
                }
                "file" => Item::File(std::path::PathBuf::from(rest)),
                _ => return Err(missing()),
            })
        };
        Ok(match key {
            "tab" => Message::BlockPalette(M::Tab(match arg {
                "recent" => Tab::Recent,
                "favorites" => Tab::Favorites,
                "libraries" => Tab::Libraries,
                _ => Tab::Current,
            })),
            "search" => Message::BlockPalette(M::Search(arg.into())),
            "view" => {
                Message::BlockPalette(M::View(ViewMode::from_u8(arg.parse().unwrap_or(1))))
            }
            "options" => Message::BlockPalette(M::ToggleOptions),
            "library" => Message::BlockPalette(M::LibraryPicked(Ok(arg.into()))),
            "up" => Message::BlockPalette(M::LibraryUp),
            "option" => {
                let (name, v) = arg.split_once(':').unwrap_or((arg, "1"));
                let on = v == "1";
                Message::BlockPalette(M::Option(match name {
                    "insertion_point" => OptionMsg::InsertionPoint(on),
                    "scale" => OptionMsg::Scale(on),
                    "uniform" => OptionMsg::Uniform(on),
                    "rotation" => OptionMsg::Rotation(on),
                    "auto" => OptionMsg::AutoPlacement(on),
                    "repeat" => OptionMsg::Repeat(on),
                    "explode" => OptionMsg::Explode(on),
                    "x" => OptionMsg::X(v.into()),
                    "y" => OptionMsg::Y(v.into()),
                    "z" => OptionMsg::Z(v.into()),
                    "angle" => OptionMsg::Angle(v.into()),
                    _ => return Err(failure("invalid_value", "Unknown palette option")),
                }))
            }
            "insert" => {
                let it = item(self, arg)?;
                self.block_dialogs.block_palette.pressed = Some(it.clone());
                Message::BlockPalette(M::Release(it))
            }
            "drop" => {
                let (spec, at) = arg
                    .rsplit_once('@')
                    .ok_or_else(|| failure("invalid_value", "drop needs @x,y"))?;
                let xy: Vec<f64> = at
                    .split(',')
                    .filter_map(|v| v.trim().parse().ok())
                    .collect();
                if xy.len() < 2 {
                    return Err(failure("invalid_value", "drop needs @x,y"));
                }
                let it = item(self, spec)?;
                let i = self.active_tab;
                self.tabs[i].last_cursor_world =
                    glam::DVec3::new(xy[0], xy[1], xy.get(2).copied().unwrap_or(0.0));
                self.block_dialogs.block_palette.pressed = Some(it);
                Message::Viewport(ViewportMsg::LeftRelease)
            }
            "menu" => {
                let (action, spec) = arg
                    .split_once(':')
                    .ok_or_else(|| failure("invalid_value", "menu needs action:item"))?;
                let action = match action {
                    "insert" => MenuAction::Insert,
                    "redefine" => MenuAction::Redefine,
                    "favorite" => MenuAction::Favorite,
                    "unfavorite" => MenuAction::Unfavorite,
                    "edit" => MenuAction::Edit,
                    "remove" => MenuAction::Remove,
                    _ => return Err(failure("invalid_value", "Unknown menu action")),
                };
                Message::BlockPalette(M::Menu(item(self, spec)?, action))
            }
            _ => return Err(failure("invalid_value", "Unknown blocks palette edit")),
        })
    }
}
