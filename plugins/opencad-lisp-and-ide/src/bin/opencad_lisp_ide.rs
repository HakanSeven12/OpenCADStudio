#![allow(non_snake_case)]
// On Windows release builds, hide the console window
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use opencad_lisp::ide::app::IdeApp;

#[cfg(windows)]
fn ensure_single_instance() -> bool {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    let name: Vec<u16> = OsStr::new("Local\\OpenCAD_LISP_IDE_SingleInstance")
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: `name` is a valid NUL-terminated UTF-16 string passed to Win32 `CreateMutexW`.
    unsafe {
        extern "system" {
            fn CreateMutexW(lpMutexAttributes: *mut std::ffi::c_void, bInitialOwner: i32, lpName: *const u16) -> *mut std::ffi::c_void;
            fn GetLastError() -> u32;
        }
        let handle = CreateMutexW(std::ptr::null_mut(), 1, name.as_ptr());
        if GetLastError() == 183 { // ERROR_ALREADY_EXISTS
            opencad_lisp::ide::server::force_foreground_ide_sync();
            return false;
        }
        let _ = handle;
    }
    true
}

#[cfg(not(windows))]
fn ensure_single_instance() -> bool {
    true
}

fn maybe_run_dcl_cli() -> Option<i32> {
    let args: Vec<String> = std::env::args().collect();
    let idx = args.iter().position(|a| a == "--translate-dcl")?;
    let Some(input) = args.get(idx + 1) else {
        eprintln!("Usage: opencad_lisp_ide --translate-dcl <file.dcl> [--mode dialog|panel] [--dialog <name>] [--lsp <file.lsp>] [-o <out.lsp>]");
        return Some(2);
    };

    let mut opts = lisp_cad::dcl::TranslateOptions::default();
    let mut out_path: Option<String> = None;
    let mut i = idx + 2;
    while i < args.len() {
        match args[i].as_str() {
            "--mode" if i + 1 < args.len() => {
                if args[i + 1].eq_ignore_ascii_case("panel") {
                    opts.target = lisp_cad::dcl::TranslateTarget::Panel;
                }
                i += 2;
            }
            "--dialog" if i + 1 < args.len() => {
                opts.dialog_name = Some(args[i + 1].clone());
                i += 2;
            }
            "--lsp" if i + 1 < args.len() => {
                match std::fs::read_to_string(&args[i + 1]) {
                    Ok(src) => opts.companion_lsp = Some(src),
                    Err(e) => {
                        eprintln!("Failed to read companion LSP '{}': {e}", args[i + 1]);
                        return Some(1);
                    }
                }
                i += 2;
            }
            "--style" if i + 1 < args.len() => {
                if args[i + 1].eq_ignore_ascii_case("palette") {
                    opts.emit_panel_style = "palette";
                }
                i += 2;
            }
            "-o" | "--out" if i + 1 < args.len() => {
                out_path = Some(args[i + 1].clone());
                i += 2;
            }
            _ => {
                i += 1;
            }
        }
    }

    match lisp_cad::dcl::translate_dcl_file(std::path::Path::new(input), &opts) {
        Ok(res) => {
            if let Some(dest) = out_path {
                if let Err(e) = std::fs::write(&dest, &res.lisp_code) {
                    eprintln!("Failed to write '{dest}': {e}");
                    return Some(1);
                }
            } else {
                print!("{}", res.lisp_code);
            }
            Some(0)
        }
        Err(e) => {
            eprintln!("DCL translation error: {e}");
            Some(1)
        }
    }
}

fn main() -> iced::Result {
    if let Some(code) = maybe_run_dcl_cli() {
        std::process::exit(code);
    }

    if !ensure_single_instance() {
        return Ok(());
    }

    iced::application(IdeApp::new, IdeApp::update, IdeApp::view)
        .title(IdeApp::title)
        .subscription(IdeApp::subscription)
        .theme(|app: &IdeApp| app.theme.clone())
        .window(iced::window::Settings {
            size: iced::Size::new(1150.0, 780.0),
            min_size: Some(iced::Size::new(640.0, 420.0)),
            exit_on_close_request: false,
            icon: iced::window::icon::from_rgba(
                include_bytes!("../../assets/icon-64.rgba").to_vec(),
                64,
                64,
            )
            .ok(),
            ..Default::default()
        })
        .run()
}
