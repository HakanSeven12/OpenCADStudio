//! Command-line interface.
//!
//! Parsing lives here; `main` interprets the result. These run modes split out
//! of the parsed args:
//!   - `--mcp`              local stdio MCP server for AI clients
//!   - `--mcp --http ADDR`  the same MCP server over streamable HTTP
//!   - `--mcp --headless`   the same MCP server on a session without a window
//!   - `--serve`            headless JSON automation server (see `app::serve`)
//!   - `--export IN OUT`    one-shot headless format conversion, then exit
//!   - `--batch SCRIPT`     run a script headless, then exit
//!   - `--each SCRIPT FILES` run a script headless on each drawing, then exit
//!   - otherwise            launch the GUI editor, configured via [`GuiConfig`]
//!
//! GUI-only options (open-file, `--new`, `--read-only`, `--script`) are stashed
//! in [`GUI_CONFIG`] for `app::boot` to read, since the iced daemon boots with
//! no arguments of its own.

use std::path::PathBuf;

use clap::Parser;

/// Open CAD Studio command-line options.
#[derive(Parser, Debug, Default)]
#[command(
    name = "OpenCADStudio",
    version = env!("OCS_FULL_VERSION"),
    long_version = concat!(
        env!("OCS_FULL_VERSION"),
        "\nrevision: ", env!("OCS_GIT_REV"),
        "\ncommit date: ", env!("OCS_COMMIT_DATE"),
        "\nprofile: ", env!("OCS_BUILD_PROFILE"),
        "\nfeatures: ", env!("OCS_BUILD_FEATURES"),
    ),
    about = crate::t!("Open CAD Studio — 2D/3D CAD editor").into_owned(),
    long_about = None,
)]
pub struct Cli {
    /// CAD files to open at startup (.dwg / .dxf / .ifccad / .ifcx). Also how the OS file
    /// association launches us when drawings are double-clicked — selecting
    /// several hands them all to one launch, so this takes a list.
    #[arg(help = crate::t!("CAD files to open at startup (.dwg / .dxf / .ifccad / .ifcx).").into_owned(), long_help = None)]
    pub files: Vec<PathBuf>,

    /// Start with a new empty drawing, ignoring any file argument.
    #[arg(long)]
    #[arg(help = crate::t!("Start with a new empty drawing.").into_owned(), long_help = None)]
    pub new: bool,

    /// Always start a new editor process, even when one is already running.
    /// Without this, opening a drawing hands it to the running editor as a tab.
    #[arg(long)]
    #[arg(help = crate::t!("Start a new editor process.").into_owned(), long_help = None)]
    pub new_instance: bool,

    /// Open read-only: editing is allowed but saving is disabled.
    #[arg(long)]
    #[arg(help = crate::t!("Open read-only: saving is disabled.").into_owned(), long_help = None)]
    pub read_only: bool,

    /// Reduce cache budgets and open DWG without its verbatim save payloads.
    #[arg(long, requires = "read_only", conflicts_with_all = ["batch", "each", "serve", "http", "export", "mcp"])]
    #[arg(help = crate::t!("Reduce memory used by read-only DWG viewing.").into_owned(), long_help = None)]
    pub low_memory: bool,

    /// Restrict the GPU backend (e.g. dx12, vulkan, gl, metal). Sets WGPU_BACKEND.
    #[arg(long, value_name = "BACKEND")]
    #[arg(help = crate::t!("GPU backend (dx12, vulkan, gl, metal). Sets WGPU_BACKEND.").into_owned(), long_help = None)]
    pub backend: Option<String>,

    /// Safe mode: force the GL backend, for flaky/hybrid GPU drivers.
    #[arg(long, visible_alias = "no-gpu")]
    #[arg(help = crate::t!("Safe mode: use the GL backend.").into_owned(), long_help = None)]
    pub safe_mode: bool,

    /// Force the packed renderer path that avoids shader storage buffers.
    /// Normally selected automatically for adapters with insufficient limits.
    #[arg(long)]
    #[arg(help = crate::t!("Use the renderer for GPUs without shader storage buffers.").into_owned(), long_help = None)]
    pub compat_renderer: bool,

    /// Run the headless JSON automation server (stdin/stdout, or --port).
    #[arg(long)]
    #[arg(help = crate::t!("Run the headless JSON automation server (stdin/stdout, or --port).").into_owned(), long_help = None)]
    pub serve: bool,

    /// Expose the running desktop editor to AI clients over MCP stdio.
    #[arg(long)]
    #[arg(help = crate::t!("Connect AI clients to the running editor over MCP stdio.").into_owned(), long_help = None)]
    pub mcp: bool,

    /// With --mcp: when no editor runs, start a document session without a
    /// window instead of the desktop editor (also OCS_MCP_HEADLESS=1).
    #[arg(long, requires = "mcp")]
    pub headless: bool,

    /// The control bridge on a headless session; started by --mcp --headless.
    #[arg(long, hide = true)]
    pub headless_session: bool,

    /// Export and synchronize AI agent MCP tool schemas to ~/.gemini/antigravity/mcp/opencadstudio/ and exit.
    #[arg(long = "sync-mcp-schemas")]
    #[arg(help = crate::t!("Export and synchronize AI agent MCP tool schemas to ~/.gemini/antigravity/mcp/opencadstudio/ and exit.").into_owned(), long_help = None)]
    pub sync_mcp_schemas: bool,

    /// TCP port for --serve (defaults to stdin/stdout).
    #[arg(long, value_name = "PORT")]
    #[arg(help = crate::t!("TCP port for --serve (defaults to stdin/stdout).").into_owned(), long_help = None)]
    pub port: Option<u16>,

    /// Expose the headless automation API as a REST HTTP server on this port.
    /// With `--mcp`: serve MCP over streamable HTTP on `[HOST:]PORT`.
    #[arg(long, value_name = "[HOST:]PORT", value_parser = parse_http_addr)]
    #[arg(
        help = crate::t!("Serve the automation API over REST on http://127.0.0.1:PORT").into_owned(),
        long_help = "Serve the automation API over REST on http://127.0.0.1:PORT.\n\
            With --mcp: serve MCP over streamable HTTP (POST /mcp) on [HOST:]PORT. \
            A bare port listens on 127.0.0.1; any other address needs OCS_MCP_TOKEN \
            (at least 32 characters). See docs/automation/README.md."
    )]
    pub http: Option<HttpAddr>,

    /// Headless convert: read IN, write OUT (format from OUT's extension), exit.
    #[arg(long, num_args = 2, value_names = ["IN", "OUT"])]
    #[arg(help = crate::t!("Convert IN to OUT using the output file extension, then exit.").into_owned(), long_help = None)]
    pub export: Option<Vec<PathBuf>>,

    /// Explicit output CAD version for --export (R14, 2000, 2004, 2007,
    /// 2010, 2013 or 2018). Without it the source document version is kept.
    #[arg(long, value_name = "VERSION", requires = "export")]
    pub target_version: Option<String>,

    /// Let --export write an older DWG or DXF target that cannot store some
    /// MTEXT data (columns, box height, background mask, line spacing), a DXF
    /// without the civil objects it cannot store, or an IFCCAD file without the
    /// objects it cannot store. Without it such an export is
    /// refused with exit code 3 and nothing is written.
    #[arg(long, requires = "export")]
    pub allow_lossy: bool,

    /// Run a command script at startup: one command line per line of FILE.
    #[arg(long, value_name = "FILE")]
    #[arg(help = crate::t!("Run a command script at startup, one command per line.").into_owned(), long_help = None)]
    pub script: Option<PathBuf>,

    /// Run a command script with no window and exit when it ends (exit
    /// code 1 when a row failed). Starts with no drawing open.
    #[arg(long, value_name = "SCRIPT", conflicts_with_all = ["each", "files"])]
    #[arg(help = crate::t!("Run a script with no window, then exit (1 if a row failed).").into_owned(), long_help = None)]
    pub batch: Option<PathBuf>,

    /// Run a command script with no window once per listed drawing: open,
    /// run, close without saving what the script did not save.
    #[arg(long, value_name = "SCRIPT", requires = "files")]
    #[arg(help = crate::t!("Run a script on each listed drawing with no window, then exit.").into_owned(), long_help = None)]
    pub each: Option<PathBuf>,

    /// Log level (error|warn|info|debug|trace). Also honours RUST_LOG.
    #[arg(long, value_name = "LEVEL")]
    #[arg(help = crate::t!("Log level (error|warn|info|debug|trace). Also reads RUST_LOG.").into_owned(), long_help = None)]
    pub log: Option<String>,

    /// Internal: probe one GPU backend offscreen (`dx12|vulkan|gl|sw`), print
    /// one JSON line on success, then exit 0/1. Spawned by the GPU backend
    /// resolver so a legacy-driver abort kills only the probe child, never
    /// the editor itself.
    #[arg(long, value_name = "BACKEND", hide = true)]
    pub gpu_probe: Option<String>,

    /// Internal: run as the plugin runner child process.
    #[arg(long, value_names = ["SOCKET", "CDYLIB"], num_args = 2, hide = true)]
    pub ocs_plugin_runner: Option<Vec<String>>,

    /// Internal: write a DWG's embedded preview to a PNG for the OS file-manager
    /// thumbnailer (`<IN> <OUT> <SIZE>`). Handled before the GUI starts.
    #[arg(long, value_names = ["IN", "OUT", "SIZE"], num_args = 3, hide = true)]
    pub dwg_thumbnail: Option<Vec<String>>,
}

/// The address `--http` takes: a port, or with `--mcp` also a host
/// (`8765`, `0.0.0.0:8765`, `[::1]:8765`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HttpAddr {
    /// The host as given, without brackets; `None` for a bare port.
    pub host: Option<String>,
    pub port: u16,
}

/// Parse `[HOST:]PORT`. The port is digits only; an IPv6 host may be put in
/// brackets, and `:PORT` is a bare port.
pub fn parse_http_addr(raw: &str) -> Result<HttpAddr, String> {
    let (host, port) = match raw.rsplit_once(':') {
        Some((host, port)) => (Some(host), port),
        None => (None, raw),
    };
    let port = port
        .bytes()
        .all(|b| b.is_ascii_digit())
        .then(|| port.parse::<u16>().ok())
        .flatten()
        .ok_or_else(|| format!("expected [HOST:]PORT, e.g. 8765 or 0.0.0.0:8765, not {raw:?}"))?;
    let host = host
        .map(|host| {
            host.strip_prefix('[')
                .and_then(|inner| inner.strip_suffix(']'))
                .unwrap_or(host)
        })
        .filter(|host| !host.is_empty())
        .map(str::to_string);
    Ok(HttpAddr { host, port })
}

pub(crate) use crate::config::low_memory_viewing;
pub use crate::config::{gui_config, GUI_CONFIG, GuiConfig};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn http_takes_a_port_or_a_host_and_port() {
        let addr = |host: Option<&str>, port| HttpAddr {
            host: host.map(str::to_string),
            port,
        };
        assert_eq!(parse_http_addr("8765"), Ok(addr(None, 8765)));
        assert_eq!(parse_http_addr(":8765"), Ok(addr(None, 8765)));
        assert_eq!(
            parse_http_addr("0.0.0.0:8765"),
            Ok(addr(Some("0.0.0.0"), 8765))
        );
        assert_eq!(parse_http_addr("[::1]:8765"), Ok(addr(Some("::1"), 8765)));
        assert_eq!(parse_http_addr("::1:8765"), Ok(addr(Some("::1"), 8765)));
        assert_eq!(
            parse_http_addr("cad.example:80"),
            Ok(addr(Some("cad.example"), 80))
        );
        for bad in ["", "x", "+80", "80a", "65536", "host:", "host:-1"] {
            assert!(parse_http_addr(bad).is_err(), "{bad:?}");
        }
        let cli =
            Cli::try_parse_from(["OpenCADStudio", "--mcp", "--http", "0.0.0.0:8765"]).unwrap();
        assert!(cli.mcp);
        assert_eq!(cli.http, Some(addr(Some("0.0.0.0"), 8765)));
    }
}
