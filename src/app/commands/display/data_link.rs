//! DATALINK and DATALINKUPDATE: tables that follow a CSV file.

use super::*;

/// The DATALINK reader: the file's text and the path to store, or why the
/// file cannot be read.
#[cfg(not(target_arch = "wasm32"))]
fn read_data_link_file(path: &str) -> Result<DataLinkCsv, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let link_path = std::fs::canonicalize(path)
        .map(|value| value.to_string_lossy().into_owned())
        .unwrap_or_else(|_| path.to_string());
    // On Windows this names the server behind a mapped drive.
    crate::servers::allow_chosen(std::path::Path::new(&link_path));
    Ok(DataLinkCsv { text, link_path })
}

pub(crate) fn parse_csv_table(text: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '"' if quoted && chars.peek() == Some(&'"') => {
                field.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            ',' if !quoted => row.push(std::mem::take(&mut field)),
            '\n' if !quoted => {
                if field.ends_with('\r') {
                    field.pop();
                }
                row.push(std::mem::take(&mut field));
                if row.iter().any(|value| !value.is_empty()) {
                    rows.push(std::mem::take(&mut row));
                } else {
                    row.clear();
                }
            }
            _ => field.push(ch),
        }
    }
    if field.ends_with('\r') {
        field.pop();
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        if row.iter().any(|value| !value.is_empty()) {
            rows.push(row);
        }
    }
    rows
}

/// Replaces a linked table's cells with the rows read from its link, growing
/// or shrinking the grid to fit, and locks every cell to the link.
pub(crate) fn apply_link_rows(
    table: &mut document::entities::Table,
    link_handle: document::Handle,
    rows: &[Vec<String>],
    first_linked_row: usize,
) {
    let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
    while table.row_count() < rows.len() {
        // A new row repeats the row above it (height, cell formats); its
        // texts are written below.
        match table.rows.last().cloned() {
            Some(row) => table.rows.push(row),
            None => {
                table.add_row();
            }
        }
    }
    while table.row_count() > rows.len() {
        table.remove_row(table.row_count() - 1);
    }
    let shown = table.column_count();
    if shown == 0 {
        while table.column_count() < columns {
            table.add_column(2.0);
        }
    } else if shown < columns {
        crate::entities::table::insert_columns_like(table, shown - 1, shown, columns - shown);
    }
    while table.column_count() > columns {
        table.remove_column(table.column_count() - 1);
    }
    for (row, values) in rows.iter().enumerate() {
        for column in 0..columns {
            if let Some(cell) = table.cell_mut(row, column) {
                cell.set_text(values.get(column).map(String::as_str).unwrap_or(""));
            }
        }
    }
    crate::modules::annotate::data_link::link_cells(table, link_handle, first_linked_row);
}

pub(crate) fn table_to_csv(table: &document::entities::Table) -> String {
    fn escape(value: &str) -> String {
        if value.contains([',', '"', '\r', '\n']) {
            format!("\"{}\"", value.replace('"', "\"\""))
        } else {
            value.to_string()
        }
    }
    table
        .rows
        .iter()
        .map(|row| {
            row.cells
                .iter()
                .map(|cell| escape(cell.text_value()))
                .collect::<Vec<_>>()
                .join(",")
        })
        .collect::<Vec<_>>()
        .join("\r\n")
}

#[cfg_attr(target_arch = "wasm32", allow(unused_variables))]
pub(super) fn start_datalink_args(
    app: &mut OpenCADStudio,
    command_text: &str,
    i: usize,
) -> Option<Task<Message>> {
    let cmd = command_text;
    let path = cmd.trim_start_matches("DATALINK").trim();
    if path.is_empty() {
        app.command_line
            .push_error(crate::t!("Usage: DATALINK <path-to-.csv>").as_ref());
        return Some(Task::none());
    }
    // Web: nothing is behind a typed path — pick the .csv through
    // the browser, read its bytes at pick time, and register them
    // in the picked-source registry; the same table-insert path
    // then runs from `DataLinkCsvPicked`.
    #[cfg(target_arch = "wasm32")]
    {
        // Say the typed argument is superseded — a silent
        // redirect looks like the input was lost.
        if !path.trim().is_empty() {
            app.command_line.push_info(
                crate::t!("The browser cannot open a typed path; pick the file instead.").as_ref(),
            );
        }
        return Some(Task::perform(crate::io::pick_datalink_csv_web(), |v0| {
            Message::DataLink(DataLinkMsg::CsvPicked(v0))
        }));
    }
    #[cfg(not(target_arch = "wasm32"))]
    Some(app.read_data_link_csv(i, cmd, path))
}

/// DATALINKUPDATE _RUN <U|W> <ALL|SEL|NAME name> — the end of the
/// interactive command: update the chosen linked tables from their
/// sources, or write them back.
pub(super) fn start_datalinkupdate_run_args(
    app: &mut OpenCADStudio,
    command_text: &str,
    i: usize,
) -> Option<Task<Message>> {
    let cmd = command_text;
    let args = cmd.trim_start_matches("DATALINKUPDATE _RUN").trim();
    if args == "NONE" {
        app.command_line
            .push_output(crate::t!("No data links exist in the current drawing.").as_ref());
        app.command_line
            .push_output(crate::t!("To create a data link, use the DATALINK command.").as_ref());
        return Some(Task::none());
    }
    let write = args.starts_with('W');
    let scope = args.get(2..).unwrap_or("").trim();
    let document = &app.tabs[i].scene.session.document;
    use crate::app::commands::extraction_eval::{LinkUpdate, LinkedCellRange};
    let wanted_link = scope.strip_prefix("NAME ").and_then(|name| {
        crate::app::annotation_data::data_link_entries(document)
            .into_iter()
            .find(|(known, _)| known.eq_ignore_ascii_case(name.trim()))
            .map(|(_, handle)| handle)
    });
    let selected: Vec<document::Handle> = if scope == "SEL" {
        app.tabs[i]
            .scene
            .selected_entities()
            .into_iter()
            .map(|(handle, _)| handle)
            .collect()
    } else {
        Vec::new()
    };
    let mut jobs = Vec::new();
    for entity in document.entities() {
        let document::EntityType::Table(table) = entity else {
            continue;
        };
        let handle = table.common.handle;
        if scope == "SEL" && !selected.contains(&handle) {
            continue;
        }
        let anchors = table.rows.iter().enumerate().flat_map(|(row, entry)| {
            entry
                .cells
                .iter()
                .enumerate()
                .filter_map(move |(column, cell)| {
                    let link = cell.data_link_handle?;
                    Some((
                        link,
                        LinkedCellRange {
                            row,
                            column,
                            rows: cell.data_link_rows.max(1) as usize,
                            columns: cell.data_link_columns.max(1) as usize,
                        },
                    ))
                })
        });
        let limit = if write { 1 } else { usize::MAX };
        jobs.extend(anchors.take(limit).filter_map(|(link, range)| {
            (matches!(scope, "ALL" | "SEL") || Some(link) == wanted_link)
                .then_some((handle, link, range))
        }));
    }
    app.command_line
        .push_output(crate::tf!("{} object(s) found.", jobs.len()).as_ref());
    if write {
        let mut refused = 0usize;
        let mut written = 0usize;
        for (table_handle, link_handle, _) in &jobs {
            let document = &app.tabs[i].scene.session.document;
            if !crate::app::annotation_data::data_link_allows_write(document, *link_handle) {
                refused += 1;
                continue;
            }
            let Some(document::EntityType::Table(table)) = document.get_entity(*table_handle)
            else {
                continue;
            };
            let csv = table_to_csv(table);
            match crate::app::annotation_data::data_link_write_path(document, *link_handle)
                .and_then(|path| std::fs::write(path, csv).map_err(|error| error.to_string()))
            {
                Ok(()) => written += 1,
                Err(error) => app.command_line.push_error(&error),
            }
        }
        if refused > 0 {
            app.command_line.push_output(
                crate::tf!(
                    "{} data link(s) do not allow their data to be written out.",
                    refused
                )
                .as_ref(),
            );
        }
        app.command_line
            .push_output(crate::tf!("{} data link(s) written out successfully.", written).as_ref());
        return Some(Task::none());
    }
    let mut updates = Vec::new();
    let mut failed = 0usize;
    for (table_handle, link_handle, range) in jobs {
        let document = &app.tabs[i].scene.session.document;
        // An extraction table is refreshed by running its saved
        // extraction again, under its title row.
        let (read, range) = match crate::app::annotation_data::extraction_table_rows(
            document,
            app.tabs[i].current_path.as_deref(),
            table_handle,
            link_handle,
        ) {
            Some(rows) => (rows, None),
            None => (
                crate::app::annotation_data::read_data_link(document, link_handle),
                Some(range),
            ),
        };
        match read {
            Ok(rows) if !rows.is_empty() => {
                updates.push(LinkUpdate {
                    table: table_handle,
                    link: link_handle,
                    rows,
                    range,
                });
            }
            _ => failed += 1,
        }
    }
    let updated = app.apply_link_updates(i, updates);
    if failed > 0 {
        app.command_line
            .push_output(crate::tf!("{} object(s) could not be updated.", failed).as_ref());
    }
    app.command_line
        .push_output(crate::tf!("{} object(s) updated successfully.", updated).as_ref());
    Some(app.finish_dispatch(command_text))
}

/// DATALINK <path.csv> — create a persistent linked table.
pub(super) fn start_datalink(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.open_data_link_manager(false);
    Some(app.finish_dispatch(command_text))
}

pub(super) fn start_datalinkupdate(
    app: &mut OpenCADStudio,
    command_text: &str,
    i: usize,
) -> Option<Task<Message>> {
    let names = crate::app::annotation_data::data_link_entries(&app.tabs[i].scene.session.document)
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    let command = crate::modules::annotate::data_link::DataLinkUpdateCommand::new(names);
    app.command_line.push_info(&command.prompt());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(app.finish_dispatch(command_text))
}

impl OpenCADStudio {
    /// DATALINK with a typed path: reads the file off the UI thread; the
    /// table's placement starts when the read ends
    /// ([`Self::finish_data_link_csv_read`]).
    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn read_data_link_csv(
        &mut self,
        i: usize,
        cmd: &str,
        path: &str,
    ) -> Task<Message> {
        self.read_data_link_csv_with(i, cmd, path, read_data_link_file)
    }

    /// [`Self::read_data_link_csv`] with the reader given, so a test can
    /// give one that panics.
    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn read_data_link_csv_with(
        &mut self,
        i: usize,
        cmd: &str,
        path: &str,
        reader: fn(&str) -> Result<DataLinkCsv, String>,
    ) -> Task<Message> {
        let read = DataLinkRead {
            tab_id: self.tabs[i].id,
            generation: self.tabs[i].document_generation,
            cmd: cmd.to_string(),
            path: path.to_string(),
        };
        let worker_path = read.path.clone();
        self.command_line.push_info(&format!("Reading {path}…"));
        crate::app::update::background_task(
            "DATALINK",
            move || reader(&worker_path),
            move |result| Message::DataLink(DataLinkMsg::CsvRead(Box::new(read), result)),
        )
    }

    /// Starts the placement of a table read by DATALINK. A result for a
    /// drawing that was closed, replaced or cleared is dropped; so is one
    /// for a drawing that is not the current one now, or that started a
    /// different command during the read (the placement is a command of
    /// the current drawing).
    pub(in crate::app) fn finish_data_link_csv_read(
        &mut self,
        read: &DataLinkRead,
        result: Result<DataLinkCsv, String>,
    ) -> Task<Message> {
        let Some(i) = self.import_target(read.tab_id, read.generation) else {
            return Task::none();
        };
        let csv = match result {
            Ok(csv) => csv,
            Err(e) => {
                let path = &read.path;
                self.command_line
                    .push_error(crate::tf!("DATALINK: cannot read \"{path}\": {e}").as_ref());
                return Task::none();
            }
        };
        if i != self.active_tab {
            self.command_line.push_error(
                "DATALINK cancelled: a different drawing became current while the file was read.",
            );
            return Task::none();
        }
        if self.tabs[i].active_cmd.is_some() {
            self.command_line.push_error(
                "DATALINK cancelled: a different command started while the file was read.",
            );
            return Task::none();
        }
        self.place_data_link_table(&csv.text, &csv.link_path);
        self.finish_dispatch(&read.cmd)
    }

    /// Build the linked table from CSV text and start the placement command —
    /// the shared tail of the native typed-path `DATALINK` read and the web
    /// picker's `DataLinkCsvPicked` (which registers the picked bytes in the
    /// picked-source registry first so the link re-reads in-session).
    pub(in crate::app) fn place_data_link_table(&mut self, csv_text: &str, link_path: &str) {
        let i = self.active_tab;
        let rows_data = parse_csv_table(csv_text);
        let nrows = rows_data.len();
        let ncols = rows_data.iter().map(|r| r.len()).max().unwrap_or(0);
        if nrows == 0 || ncols == 0 {
            self.command_line
                .push_error(crate::t!("DATALINK: the CSV file is empty.").as_ref());
            return;
        }
        use document::entities::TableBuilder;
        use document::types::Vector3;
        let mut table = TableBuilder::new(nrows, ncols)
            .at(Vector3::new(0.0, 0.0, 0.0))
            .row_height(0.5)
            .column_width(2.0)
            .build();
        for (r, row) in rows_data.iter().enumerate() {
            for (c, cell) in row.iter().enumerate() {
                table.set_cell_text(r, c, cell);
            }
        }
        let doc = &self.tabs[i].scene.session.document;
        let current_style = doc.header.current_table_style_name.clone();
        table.table_style_handle = doc
            .objects
            .iter()
            .find_map(|(handle, object)| match object {
                document::objects::ObjectType::TableStyle(style)
                    if style.name.eq_ignore_ascii_case(&current_style) =>
                {
                    Some(*handle)
                }
                _ => None,
            });
        let command =
            crate::modules::annotate::data_link::DataLinkPlaceCommand::new(table, link_path);
        self.command_line
            .push_info(&crate::command::CadCommand::prompt(&command));
        self.tabs[i].active_cmd = Some(Box::new(command));
    }
}

#[cfg(test)]
mod datalink_read_tests {
    use crate::app::OpenCADStudio;

    fn new_app() -> OpenCADStudio {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        app
    }

    /// A CSV file with a header row and two rows, written under `name`.
    fn csv_file(name: &str) -> String {
        let path =
            std::env::temp_dir().join(format!("ocs-datalink-{name}-{}.csv", std::process::id()));
        std::fs::write(&path, "NAME,QTY\nBolt,12\nNut,30\n").expect("write the CSV file");
        path.to_string_lossy().replace('\\', "/")
    }

    fn command_name(app: &OpenCADStudio, i: usize) -> Option<&'static str> {
        app.tabs[i]
            .active_cmd
            .as_ref()
            .map(|command| command.name())
    }

    fn last_line(app: &OpenCADStudio) -> String {
        app.command_line
            .history
            .last()
            .map(|entry| entry.text.clone())
            .unwrap_or_default()
    }

    /// The placement starts only when the read ends.
    #[test]
    fn the_placement_starts_only_when_the_read_ends() {
        let mut app = new_app();
        let i = app.active_tab;
        let path = csv_file("placed");
        let task = app.dispatch_command(&format!("DATALINK {path}"));
        assert_eq!(command_name(&app, i), None, "no placement during the read");
        assert_eq!(last_line(&app), format!("ⓘ Reading {path}…"));
        app.drive_headless_task(task).expect("the read task");
        assert_eq!(command_name(&app, i), Some("DATALINK"));
        assert_eq!(
            app.tabs[i].last_cmd.as_deref(),
            Some(format!("DATALINK {path}").as_str())
        );
        let _ = std::fs::remove_file(path);
    }

    /// A file that cannot be read gives the error when the read ends.
    #[test]
    fn a_missing_file_is_an_error() {
        let mut app = new_app();
        let i = app.active_tab;
        let task = app.dispatch_command("DATALINK /no/such/table.csv");
        app.drive_headless_task(task).expect("the read task");
        assert_eq!(command_name(&app, i), None);
        assert!(app
            .command_line
            .last_error
            .as_deref()
            .is_some_and(|e| e.starts_with("DATALINK: cannot read \"/no/such/table.csv\"")));
    }

    /// A reader that panics gives an error, and no placement starts.
    #[test]
    fn a_reader_panic_is_an_error() {
        let mut app = new_app();
        let i = app.active_tab;
        let task = app.read_data_link_csv_with(i, "DATALINK panics.csv", "panics.csv", |_| {
            panic!("a reader bug")
        });
        app.drive_headless_task(task).expect("the read task");
        assert_eq!(
            app.command_line.last_error.as_deref(),
            Some("DATALINK failed: a reader bug")
        );
        assert_eq!(command_name(&app, i), None);
    }

    /// A command started during the read stays; the table is not placed.
    #[test]
    fn a_command_started_during_the_read_stays() {
        let mut app = new_app();
        let i = app.active_tab;
        let path = csv_file("other-command");
        let task = app.dispatch_command(&format!("DATALINK {path}"));
        let _ = app.dispatch_command("LINE");
        let started = command_name(&app, i);
        assert!(
            started.is_some_and(|name| name != "DATALINK"),
            "{started:?}"
        );
        app.drive_headless_task(task).expect("the read task");
        assert_eq!(command_name(&app, i), started);
        assert_eq!(
            app.command_line.last_error.as_deref(),
            Some("DATALINK cancelled: a different command started while the file was read.")
        );
        let _ = std::fs::remove_file(path);
    }

    /// When a different drawing became current during the read, neither
    /// drawing starts the placement.
    #[test]
    fn a_drawing_made_current_during_the_read_gets_no_placement() {
        let mut app = new_app();
        let i = app.active_tab;
        let path = csv_file("other-drawing");
        let task = app.dispatch_command(&format!("DATALINK {path}"));
        app.push_test_document();
        app.active_tab = app.tabs.len() - 1;
        let j = app.active_tab;
        assert_ne!(i, j);
        app.drive_headless_task(task).expect("the read task");
        assert_eq!(command_name(&app, i), None);
        assert_eq!(command_name(&app, j), None);
        assert_eq!(
            app.command_line.last_error.as_deref(),
            Some("DATALINK cancelled: a different drawing became current while the file was read.")
        );
        let _ = std::fs::remove_file(path);
    }

    /// A result for a drawing that was replaced during the read is
    /// dropped.
    #[test]
    fn a_read_for_a_replaced_drawing_is_dropped() {
        let mut app = new_app();
        let i = app.active_tab;
        let path = csv_file("replaced");
        let task = app.dispatch_command(&format!("DATALINK {path}"));
        app.tabs[i].document_generation += 1;
        app.drive_headless_task(task).expect("the read task");
        assert_eq!(command_name(&app, i), None);
        assert!(app
            .command_line
            .history
            .iter()
            .any(|entry| entry.text.contains("was replaced or cleared")));
        let _ = std::fs::remove_file(path);
    }
}
