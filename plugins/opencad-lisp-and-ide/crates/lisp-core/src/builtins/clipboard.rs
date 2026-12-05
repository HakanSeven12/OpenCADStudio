use crate::ast::Value;
use crate::env::Env;
use crate::error::LispError;

#[cfg(windows)]
mod platform {
    use std::ffi::c_void;

    const CF_UNICODETEXT: u32 = 13;
    const GMEM_MOVEABLE: u32 = 0x0002;

    #[link(name = "user32")]
    extern "system" {
        fn OpenClipboard(hWndNewOwner: *mut c_void) -> i32;
        fn CloseClipboard() -> i32;
        fn EmptyClipboard() -> i32;
        fn GetClipboardData(uFormat: u32) -> *mut c_void;
        fn SetClipboardData(uFormat: u32, hMem: *mut c_void) -> *mut c_void;
        fn IsClipboardFormatAvailable(uFormat: u32) -> i32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GlobalAlloc(uFlags: u32, dwBytes: usize) -> *mut c_void;
        fn GlobalFree(hMem: *mut c_void) -> *mut c_void;
        fn GlobalLock(hMem: *mut c_void) -> *mut c_void;
        fn GlobalSize(hMem: *mut c_void) -> usize;
        fn GlobalUnlock(hMem: *mut c_void) -> i32;
    }

    struct GlobalLockGuard(*mut c_void);
    impl Drop for GlobalLockGuard {
        fn drop(&mut self) {
            // SAFETY: Constructed only after a successful `GlobalLock`.
            unsafe {
                GlobalUnlock(self.0);
            }
        }
    }

    struct GlobalAllocGuard(Option<*mut c_void>);
    impl Drop for GlobalAllocGuard {
        fn drop(&mut self) {
            if let Some(h) = self.0 {
                // SAFETY: `h` was allocated by `GlobalAlloc` and not transferred to Windows.
                unsafe {
                    GlobalFree(h);
                }
            }
        }
    }

    pub fn get_text() -> Result<Option<String>, String> {
        // SAFETY: Standard Win32 clipboard API calls guarded by `ClipGuard` to always close
        // the clipboard handle; `GlobalLock` pointer is checked non-null and bounded by `GlobalSize`.
        unsafe {
            if OpenClipboard(std::ptr::null_mut()) == 0 {
                return Err("Failed to open clipboard".to_string());
            }
            struct ClipGuard;
            impl Drop for ClipGuard {
                fn drop(&mut self) {
                    // SAFETY: `ClipGuard` is only constructed after a successful `OpenClipboard`.
                    unsafe {
                        CloseClipboard();
                    }
                }
            }
            let _guard = ClipGuard;

            if IsClipboardFormatAvailable(CF_UNICODETEXT) == 0 {
                return Ok(None);
            }

            let handle = GetClipboardData(CF_UNICODETEXT);
            if handle.is_null() {
                return Ok(None);
            }

            let max_units = GlobalSize(handle) / std::mem::size_of::<u16>();
            let ptr = GlobalLock(handle) as *const u16;
            if ptr.is_null() {
                return Ok(None);
            }
            let _lock_guard = GlobalLockGuard(handle);

            let mut len = 0;
            while len < max_units && *ptr.add(len) != 0 {
                len += 1;
            }
            let slice = std::slice::from_raw_parts(ptr, len);
            let text = String::from_utf16_lossy(slice);

            Ok(Some(text))
        }
    }

    pub fn set_text(text: &str) -> Result<(), String> {
        // SAFETY: Standard Win32 clipboard API calls; allocated global memory matches the exact
        // byte length of `utf16`, is freed on error, and ownership transfers on `SetClipboardData`.
        unsafe {
            if OpenClipboard(std::ptr::null_mut()) == 0 {
                return Err("Failed to open clipboard".to_string());
            }
            struct ClipGuard;
            impl Drop for ClipGuard {
                fn drop(&mut self) {
                    // SAFETY: `ClipGuard` is only constructed after a successful `OpenClipboard`.
                    unsafe {
                        CloseClipboard();
                    }
                }
            }
            let _guard = ClipGuard;

            EmptyClipboard();

            let utf16: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
            let byte_count = utf16.len() * std::mem::size_of::<u16>();

            let handle = GlobalAlloc(GMEM_MOVEABLE, byte_count);
            if handle.is_null() {
                return Err("Failed to allocate global memory for clipboard".to_string());
            }
            let mut alloc_guard = GlobalAllocGuard(Some(handle));

            {
                let dest = GlobalLock(handle) as *mut u16;
                if dest.is_null() {
                    return Err("Failed to lock global memory".to_string());
                }
                let _lock_guard = GlobalLockGuard(handle);
                std::ptr::copy_nonoverlapping(utf16.as_ptr(), dest, utf16.len());
            }

            if SetClipboardData(CF_UNICODETEXT, handle).is_null() {
                return Err("Failed to set clipboard data".to_string());
            }
            // Ownership transferred to the clipboard; do not call `GlobalFree`.
            alloc_guard.0 = None;

            Ok(())
        }
    }
}

#[cfg(not(windows))]
mod platform {
    use std::io::Write;
    use std::process::{Command, Stdio};
    use std::sync::Mutex;

    static FALLBACK_CLIPBOARD: Mutex<Option<String>> = Mutex::new(None);

    fn run_read(cmd: &str, args: &[&str]) -> Option<String> {
        let output = Command::new(cmd)
            .args(args)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .ok()?;
        output.status.success().then(|| String::from_utf8_lossy(&output.stdout).into_owned())
    }

    fn run_write(cmd: &str, args: &[&str], text: &str) -> bool {
        let Ok(mut child) = Command::new(cmd)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        else {
            return false;
        };
        if let Some(mut stdin) = child.stdin.take() {
            if stdin.write_all(text.as_bytes()).is_err() {
                return false;
            }
        }
        child.wait().map(|s| s.success()).unwrap_or(false)
    }

    pub fn get_text() -> Result<Option<String>, String> {
        #[cfg(target_os = "macos")]
        if let Some(text) = run_read("pbpaste", &[]) {
            return Ok(Some(text));
        }

        #[cfg(not(target_os = "macos"))]
        {
            if std::env::var_os("WAYLAND_DISPLAY").is_some() {
                if let Some(text) = run_read("wl-paste", &["--no-newline"]) {
                    return Ok(Some(text));
                }
            }
            if std::env::var_os("DISPLAY").is_some() {
                if let Some(text) = run_read("xclip", &["-selection", "clipboard", "-o"])
                    .or_else(|| run_read("xsel", &["--clipboard", "--output"]))
                {
                    return Ok(Some(text));
                }
            }
        }

        Ok(FALLBACK_CLIPBOARD
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone())
    }

    pub fn set_text(text: &str) -> Result<(), String> {
        *FALLBACK_CLIPBOARD
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(text.to_string());

        #[cfg(target_os = "macos")]
        {
            let _ = run_write("pbcopy", &[], text);
        }

        #[cfg(not(target_os = "macos"))]
        {
            let mut wrote = false;
            if std::env::var_os("WAYLAND_DISPLAY").is_some() {
                wrote = run_write("wl-copy", &[], text);
            }
            if !wrote && std::env::var_os("DISPLAY").is_some() {
                let _ = run_write("xclip", &["-selection", "clipboard"], text)
                    || run_write("xsel", &["--clipboard", "--input"], text);
            }
        }

        Ok(())
    }
}

pub fn register(env: &mut Env) {
    // ── GET_CLIPBOARD ─────────────────────────────────────────────────────────
    // Usage: (get_clipboard)
    // Returns: string content of clipboard, or nil if empty / non-text
    env.def_subr("GET_CLIPBOARD", |_args, _| {
        match platform::get_text() {
            Ok(Some(s)) => Ok(Value::Str(s)),
            Ok(None) => Ok(Value::Nil),
            Err(e) => Err(LispError::Io(format!("get_clipboard error: {}", e))),
        }
    });

    // ── SET_CLIPBOARD ─────────────────────────────────────────────────────────
    // Usage: (set_clipboard "text to copy")
    // Returns: "text to copy" on success, or nil / error
    env.def_subr("SET_CLIPBOARD", |args, _| {
        if args.len() != 1 {
            return Err(LispError::WrongArgCount { expected: "1 (text)", actual: args.len() });
        }
        let text = match &args[0] {
            Value::Str(s) => s.clone(),
            Value::Nil => String::new(),
            other => other.to_string(),
        };

        match platform::set_text(&text) {
            Ok(_) => Ok(Value::Str(text)),
            Err(e) => Err(LispError::Io(format!("set_clipboard error: {}", e))),
        }
    });
}
