use serde::{Deserialize, Serialize};

fn default_one() -> usize {
    1
}

/// A breakpoint placed on an opening parenthesis `(` of an S-expression (1-based line and column).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ParenBreakpoint {
    pub line: usize,
    pub col: usize,
}

impl ParenBreakpoint {
    pub fn new(line: usize, col: usize) -> Self {
        Self { line, col }
    }
}

/// Commands sent from the IDE to the running debugger.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DebugCommand {
    Continue,
    StepOver,
    StepInto,
    StepOut,
    Stop,
    SetBreakpoints(Vec<ParenBreakpoint>),
}

/// Events sent from the debugger worker to the IDE.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DebugEvent {
    Paused {
        filename: String,
        line: usize,
        #[serde(default = "default_one")]
        col: usize,
        #[serde(default)]
        end_line: usize,
        #[serde(default)]
        end_col: usize,
        #[serde(default)]
        expr_preview: String,
        locals: Vec<(String, String, String)>, // (name, type_name, repr_val)
        stack: Vec<(String, usize, String)>,   // (func_name, lineno, filename)
    },
    Finished,
    Error(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ReplMode {
    Python,
    #[default]
    Lisp,
}

/// Messages sent from the standalone OCIDE application to the CAD plugin runner.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum IdeToPlugin {
    Ping,
    RunScript {
        title: String,
        code: String,
    },
    DebugScript {
        title: String,
        code: String,
        breakpoints: Vec<ParenBreakpoint>,
        step_into: bool,
    },
    DebugCmd(DebugCommand),
    ReplEval {
        code: String,
        #[serde(default)]
        mode: ReplMode,
    },
    SyncBreakpoints {
        file: String,
        breakpoints: Vec<ParenBreakpoint>,
    },
    RestartScript {
        title: String,
        code: String,
        breakpoints: Vec<ParenBreakpoint>,
    },
}

/// Messages sent from the CAD plugin runner to the standalone OCIDE application.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum PluginToIde {
    Pong,
    FocusWindow,
    FocusCad,
    ConsoleOutput {
        text: String,
        is_error: bool,
    },
    DebugEvt(DebugEvent),
    SelectionChanged {
        handles: Vec<u64>,
    },
    HostClosing,
}

/// Returns the path to the file storing the active IDE IPC port inside the plugin directory.
pub fn port_file_path() -> std::path::PathBuf {
    crate::paths::plugin_data_file("ocide_port.txt")
}

pub const MAX_AUTH_LINE_BYTES: usize = 8 * 1024;
pub const MAX_IPC_LINE_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_AUTOMATION_REPLY_BYTES: usize = 1024 * 1024;

pub fn read_bounded_line<R: std::io::BufRead>(
    reader: &mut R,
    max_bytes: usize,
) -> std::io::Result<Option<String>> {
    use std::io::{BufRead, Read};
    let mut buf = Vec::new();
    let limit = max_bytes.saturating_add(1) as u64;
    let n = reader.take(limit).read_until(b'\n', &mut buf)?;
    if n == 0 {
        return Ok(None);
    }
    if buf.ends_with(b"\n") {
        buf.pop();
        if buf.ends_with(b"\r") {
            buf.pop();
        }
    } else if buf.len() > max_bytes {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("IPC line exceeded maximum length of {max_bytes} bytes"),
        ));
    }
    if buf.len() > max_bytes {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("IPC line exceeded maximum length of {max_bytes} bytes"),
        ));
    }
    String::from_utf8(buf)
        .map(Some)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn read_bounded_line_enforces_limit_and_strips_crlf() {
        let mut r = Cursor::new(b"hello\r\nworld\n".to_vec());
        assert_eq!(read_bounded_line(&mut r, 16).unwrap(), Some("hello".into()));
        assert_eq!(read_bounded_line(&mut r, 16).unwrap(), Some("world".into()));
        assert_eq!(read_bounded_line(&mut r, 16).unwrap(), None);

        let mut exact = Cursor::new(b"abcd\n".to_vec());
        assert_eq!(read_bounded_line(&mut exact, 4).unwrap(), Some("abcd".into()));

        let mut too_long = Cursor::new(vec![b'x'; 100]);
        let err = read_bounded_line(&mut too_long, 16).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);
    }
}
