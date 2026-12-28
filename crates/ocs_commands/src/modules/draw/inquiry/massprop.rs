// The closing question of MASSPROP: keep the analysis in a file or a table.

use crate::command::{CadCommand, CmdOption, CmdResult, InputKind};
use crate::t;
use glam::DVec3;

/// Asked once MASSPROP has written its report. The answers run
/// `MASSPROP FILE` and `MASSPROP TABLE x,y,z`, which use that report.
#[derive(Default)]
pub struct MassPropOutputCommand {
    placing: bool,
}

impl CadCommand for MassPropOutputCommand {
    fn name(&self) -> &'static str {
        "MASSPROP"
    }

    fn prompt(&self) -> String {
        if self.placing {
            t!("Specify insertion point:").into_owned()
        } else {
            t!("Write analysis to a file or a table? [File/Table/No] <No>:").into_owned()
        }
    }

    fn options(&self) -> Vec<CmdOption> {
        if self.placing {
            return Vec::new();
        }
        vec![
            CmdOption::new("File", "F"),
            CmdOption::new("Table", "T"),
            CmdOption::new("No", "N"),
        ]
    }

    fn input_kind(&self) -> InputKind {
        if self.placing {
            InputKind::Point
        } else {
            InputKind::SingleToken
        }
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        if self.placing {
            return None;
        }
        let answer = text.trim().trim_start_matches('_').to_ascii_uppercase();
        Some(match answer.as_str() {
            "" | "N" | "NO" => CmdResult::Cancel,
            // "Write analysis to a file? [Yes/No]" in scripts.
            "F" | "FILE" | "Y" | "YES" => CmdResult::Dispatch("MASSPROP FILE".into()),
            "T" | "TABLE" => {
                self.placing = true;
                CmdResult::NeedPoint
            }
            // A script or a user going on with the next command: the report has
            // been shown, so the question need not be answered first.
            _ if answer.len() > 2 => CmdResult::Dispatch(text.trim().to_owned()),
            _ => CmdResult::ReportError(t!("Invalid option keyword.").into_owned()),
        })
    }

    fn on_point(&mut self, point: DVec3) -> CmdResult {
        if !self.placing {
            return CmdResult::NeedPoint;
        }
        CmdResult::Dispatch(format!(
            "MASSPROP TABLE {:?},{:?},{:?}",
            point.x, point.y, point.z
        ))
    }

    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Cancel
    }
}
