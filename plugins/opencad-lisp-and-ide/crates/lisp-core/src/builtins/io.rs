use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::{self, BufRead, BufReader, BufWriter, Read, Write};
use std::path::Path;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use crate::ast::{FileHandle, Value};
use crate::env::Env;
use crate::error::LispError;

enum FileStream {
    Reader(BufReader<File>),
    Writer(BufWriter<File>),
}

/// Text as a file opened in text mode stores it: on Windows every line feed
/// is written as CR LF, as the reference does.
fn text_mode(text: &str) -> std::borrow::Cow<'_, str> {
    if cfg!(windows) && text.contains('\n') {
        std::borrow::Cow::Owned(text.replace('\n', "\r\n"))
    } else {
        std::borrow::Cow::Borrowed(text)
    }
}

static NEXT_FD: AtomicUsize = AtomicUsize::new(1);
static FILE_TABLE: Mutex<Option<HashMap<usize, FileStream>>> = Mutex::new(None);
static LISP_ENV_VARS: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);

fn with_file_table<F, R>(f: F) -> R
where
    F: FnOnce(&mut HashMap<usize, FileStream>) -> R,
{
    let mut guard = FILE_TABLE.lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_none() {
        *guard = Some(HashMap::new());
    }
    f(guard.as_mut().unwrap())
}

fn close_fd(fd: usize) {
    with_file_table(|table| {
        if let Some(FileStream::Writer(mut w)) = table.remove(&fd) {
            let _ = w.flush();
        }
    });
}

/// Flushes every currently open buffered file writer to the OS.
/// Called when a top-level evaluation finishes and before `open` opens a file
/// so routines that omit `(close f)` or read back an unclosed file never see
/// truncated or empty output.
pub fn flush_open_writers() {
    with_file_table(|table| {
        for stream in table.values_mut() {
            if let FileStream::Writer(w) = stream {
                let _ = w.flush();
            }
        }
    });
}

/// Read an environment variable set by `(setenv ...)`, falling back to the OS process env.
pub fn get_env_var(name: &str) -> Option<String> {
    if let Some(val) = LISP_ENV_VARS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .and_then(|map| map.get(name).cloned())
    {
        return Some(val);
    }
    std::env::var(name).ok()
}

fn decode_cp1252_or_utf8(bytes: &[u8]) -> String {
    if let Ok(s) = std::str::from_utf8(bytes) {
        return s.to_string();
    }
    ansi_encoding().decode_without_bom_handling(bytes).0.into_owned()
}

/// Text in the character set named `label` ("iso-8859-1", "shift_jis"), or in
/// Windows-1252 when the name is not known.
pub fn decode_labelled(bytes: &[u8], label: &str) -> String {
    let encoding = encoding_rs::Encoding::for_label(label.as_bytes()).unwrap_or(encoding_rs::WINDOWS_1252);
    encoding.decode_without_bom_handling(bytes).0.into_owned()
}

/// The system's ANSI code page, which a file saved as "ANSI" (Notepad and
/// similar editors) is written in: Windows-1253 on a Greek system,
/// Windows-1251 on a Russian one. Windows-1252 when it is not known.
pub fn ansi_encoding() -> &'static encoding_rs::Encoding {
    static ENCODING: std::sync::OnceLock<&'static encoding_rs::Encoding> = std::sync::OnceLock::new();
    ENCODING.get_or_init(|| code_page_encoding(system_code_page()).unwrap_or(encoding_rs::WINDOWS_1252))
}

#[cfg(windows)]
fn system_code_page() -> u32 {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetACP() -> u32;
    }
    // SAFETY: GetACP takes no arguments and only reads process state.
    unsafe { GetACP() }
}

/// Elsewhere there is no ANSI code page: the one Windows would use for the
/// locale's language.
#[cfg(not(windows))]
fn system_code_page() -> u32 {
    let locale = ["LC_ALL", "LC_CTYPE", "LANG"]
        .iter()
        .filter_map(|k| std::env::var(k).ok())
        .find(|v| !v.is_empty())
        .unwrap_or_default();
    let lang = locale.split(['_', '.', '@', '-']).next().unwrap_or("").to_ascii_lowercase();
    match lang.as_str() {
        "el" => 1253,
        "ru" | "uk" | "be" | "bg" | "sr" | "mk" => 1251,
        "pl" | "cs" | "sk" | "hu" | "sl" | "hr" | "ro" => 1250,
        "tr" | "az" => 1254,
        "he" => 1255,
        "ar" | "fa" | "ur" => 1256,
        "lt" | "lv" | "et" => 1257,
        "vi" => 1258,
        "th" => 874,
        "ja" => 932,
        "zh" if locale.contains("TW") || locale.contains("HK") => 950,
        "zh" => 936,
        "ko" => 949,
        _ => 1252,
    }
}

fn code_page_encoding(code_page: u32) -> Option<&'static encoding_rs::Encoding> {
    Some(match code_page {
        874 => encoding_rs::WINDOWS_874,
        932 => encoding_rs::SHIFT_JIS,
        936 => encoding_rs::GBK,
        949 => encoding_rs::EUC_KR,
        950 => encoding_rs::BIG5,
        1250 => encoding_rs::WINDOWS_1250,
        1251 => encoding_rs::WINDOWS_1251,
        1252 => encoding_rs::WINDOWS_1252,
        1253 => encoding_rs::WINDOWS_1253,
        1254 => encoding_rs::WINDOWS_1254,
        1255 => encoding_rs::WINDOWS_1255,
        1256 => encoding_rs::WINDOWS_1256,
        1257 => encoding_rs::WINDOWS_1257,
        1258 => encoding_rs::WINDOWS_1258,
        _ => return None,
    })
}

/// Decode `.lsp` source bytes as UTF-8 (stripping an optional UTF-8 BOM), falling back to the system's ANSI code page.
pub fn decode_lsp_bytes(bytes: &[u8]) -> String {
    let s = decode_cp1252_or_utf8(bytes);
    s.strip_prefix('\u{FEFF}').unwrap_or(&s).to_string()
}

fn read_line_raw(reader: &mut impl BufRead) -> io::Result<Option<String>> {
    let mut buf = Vec::new();
    let n = reader.read_until(b'\n', &mut buf)?;
    if n == 0 {
        return Ok(None);
    }
    if buf.last() == Some(&b'\n') {
        buf.pop();
        if buf.last() == Some(&b'\r') {
            buf.pop();
        }
    }
    Ok(Some(decode_cp1252_or_utf8(&buf)))
}

fn write_to_dest(file_arg: Option<&Value>, text: &str, bytes_when_file: &[u8], op: &str) -> Result<(), LispError> {
    match file_arg {
        None | Some(Value::Nil) => {
            crate::write_output(text);
            Ok(())
        }
        Some(Value::File(fh)) => {
            let fd = fh.id();
            with_file_table(|table| {
                if let Some(FileStream::Writer(file)) = table.get_mut(&fd) {
                    file.write_all(bytes_when_file)
                        .map_err(|e| LispError::Io(format!("{op} error: {e}")))?;
                    Ok(())
                } else {
                    Err(LispError::Io(format!("Invalid file descriptor for writing: {fd}")))
                }
            })
        }
        Some(other) => Err(LispError::TypeError {
            expected: "file descriptor or nil",
            actual: other.to_string(),
        }),
    }
}

thread_local! {
    static CFG: std::cell::RefCell<std::collections::HashMap<String, String>> = Default::default();
}

/// The setcfg key in one case, or None when it is not under "AppData/".
fn cfg_key(key: &str) -> Option<String> {
    let upper = key.to_ascii_uppercase();
    upper.strip_prefix("APPDATA/").filter(|rest| !rest.is_empty()).map(|_| upper.clone())
}

pub fn register(env: &mut Env) {
    // ── Output Primitives ─────────────────────────────────────────────────────

    env.def_subr("PRINC", |args, _| {
        if args.is_empty() {
            return Ok(Value::quiet_symbol());
        }
        if args.len() > 2 {
            return Err(LispError::WrongArgCount { expected: "1 or 2", actual: args.len() });
        }
        let val = &args[0];
        let text = match val {
            Value::Str(s) => s.clone(),
            other => other.to_string(),
        };
        write_to_dest(args.get(1), &text, text_mode(&text).as_bytes(), "princ")?;
        Ok(val.clone())
    });

    env.def_subr("PRIN1", |args, _| {
        if args.is_empty() {
            return Ok(Value::quiet_symbol());
        }
        if args.len() > 2 {
            return Err(LispError::WrongArgCount { expected: "1 or 2", actual: args.len() });
        }
        let val = &args[0];
        let text = val.to_string();
        write_to_dest(args.get(1), &text, text_mode(&text).as_bytes(), "prin1")?;
        Ok(val.clone())
    });

    env.def_subr("PRINT", |args, _| {
        if args.is_empty() {
            crate::write_output("\n");
            return Ok(Value::quiet_symbol());
        }
        if args.len() > 2 {
            return Err(LispError::WrongArgCount { expected: "0, 1, or 2", actual: args.len() });
        }
        let val = &args[0];
        let text = format!("\n{} ", val);
        write_to_dest(args.get(1), &text, text_mode(&text).as_bytes(), "print")?;
        Ok(val.clone())
    });

    env.def_subr("PROMPT", |args, _| {
        if args.len() != 1 {
            return Err(LispError::WrongArgCount { expected: "1", actual: args.len() });
        }
        match &args[0] {
            Value::Str(s) => {
                crate::write_output(s);
                Ok(Value::Nil)
            }
            other => Err(LispError::TypeError { expected: "string prompt", actual: other.to_string() }),
        }
    });

    // ── File I/O Primitives ───────────────────────────────────────────────────

    env.def_subr("OPEN", |args, _| {
        if args.len() != 2 {
            return Err(LispError::WrongArgCount { expected: "2 (filename mode)", actual: args.len() });
        }
        let filename = match &args[0] {
            Value::Str(s) => s,
            other => return Err(LispError::TypeError { expected: "filename string", actual: other.to_string() }),
        };
        let mode = match &args[1] {
            Value::Str(s) => s.to_ascii_lowercase(),
            other => return Err(LispError::TypeError { expected: "mode string (\"r\", \"w\", \"a\")", actual: other.to_string() }),
        };

        // Flush any open buffered writers first so reading back an unclosed
        // file written earlier in the same routine sees all buffered bytes.
        flush_open_writers();

        let opened = match mode.as_str() {
            "r" => File::open(filename).map(|file| FileStream::Reader(BufReader::new(file))),
            "w" => File::create(filename).map(|f| FileStream::Writer(BufWriter::new(f))),
            "a" => OpenOptions::new()
                .create(true)
                .append(true)
                .open(filename)
                .map(|f| FileStream::Writer(BufWriter::new(f))),
            other => return Err(LispError::Eval(format!("Unknown open mode: '{}' (must be \"r\", \"w\", or \"a\")", other))),
        };
        // A file that cannot be opened (missing, missing folder, no access) gives nil.
        let Ok(stream) = opened else {
            return Ok(Value::Nil);
        };

        let fd = NEXT_FD.fetch_add(1, Ordering::SeqCst);
        with_file_table(|table| {
            table.insert(fd, stream);
        });

        Ok(Value::File(Rc::new(FileHandle::new(fd, Some(close_fd)))))
    });

    env.def_subr("CLOSE", |args, _| {
        if args.len() != 1 {
            return Err(LispError::WrongArgCount { expected: "1 (file-descriptor)", actual: args.len() });
        }
        match &args[0] {
            Value::File(fh) => {
                let fd = fh.id();
                let flush_res = with_file_table(|table| {
                    if let Some(FileStream::Writer(mut w)) = table.remove(&fd) {
                        w.flush()
                    } else {
                        Ok(())
                    }
                });
                flush_res.map_err(|e| LispError::Io(format!("close flush error: {e}")))?;
                Ok(Value::Nil)
            }
            other => Err(LispError::TypeError { expected: "file descriptor", actual: other.to_string() }),
        }
    });

    env.def_subr("READ-LINE", |args, _| {
        if args.len() > 1 {
            return Err(LispError::WrongArgCount { expected: "0 or 1", actual: args.len() });
        }

        if args.len() == 1 {
            match &args[0] {
                Value::File(fh) => {
                    let fd = fh.id();
                    with_file_table(|table| {
                        if let Some(FileStream::Reader(reader)) = table.get_mut(&fd) {
                            match read_line_raw(reader) {
                                Ok(Some(s)) => Ok(Value::Str(s)),
                                Ok(None) => Ok(Value::Nil),
                                Err(e) => Err(LispError::Io(format!("read-line error: {e}"))),
                            }
                        } else {
                            Err(LispError::Io(format!("Invalid file descriptor for reading: {}", fd)))
                        }
                    })
                }
                Value::Nil => {
                    let stdin = io::stdin();
                    let mut lock = stdin.lock();
                    Ok(read_line_raw(&mut lock).ok().flatten().map(Value::Str).unwrap_or(Value::Nil))
                }
                other => Err(LispError::TypeError { expected: "file descriptor or nil", actual: other.to_string() }),
            }
        } else {
            let stdin = io::stdin();
            let mut lock = stdin.lock();
            Ok(read_line_raw(&mut lock).ok().flatten().map(Value::Str).unwrap_or(Value::Nil))
        }
    });

    env.def_subr("WRITE-LINE", |args, _| {
        if args.is_empty() || args.len() > 2 {
            return Err(LispError::WrongArgCount { expected: "1 or 2 (string [file-descriptor])", actual: args.len() });
        }
        let text = match &args[0] {
            Value::Str(s) => s.clone(),
            other => {
                return Err(LispError::TypeError {
                    expected: "string",
                    actual: other.to_string(),
                })
            }
        };
        let stdout_line = format!("{}\n", text);
        write_to_dest(
            args.get(1),
            &stdout_line,
            text_mode(&stdout_line).as_bytes(),
            "write-line",
        )?;
        Ok(Value::Str(text))
    });

    env.def_subr("FINDFILE", |args, _| {
        if args.len() != 1 {
            return Err(LispError::WrongArgCount { expected: "1", actual: args.len() });
        }
        let filename = match &args[0] {
            Value::Str(s) => s,
            other => return Err(LispError::TypeError { expected: "filename string", actual: other.to_string() }),
        };

        let path = Path::new(filename);
        if path.exists() {
            // A full path, without the `\\?\` prefix `canonicalize` adds on Windows.
            if let Ok(abs) = std::path::absolute(path) {
                return Ok(Value::Str(abs.to_string_lossy().into_owned()));
            }
            Ok(Value::Str(filename.clone()))
        } else {
            Ok(Value::Nil)
        }
    });

    env.def_subr("LOAD", |args, env_rc| {
        if args.is_empty() || args.len() > 2 {
            return Err(LispError::WrongArgCount { expected: "1 or 2 (filename [on-failure])", actual: args.len() });
        }
        let mut filename = match &args[0] {
            Value::Str(s) => s.clone(),
            Value::Sym(s) => s.to_string(),
            other => return Err(LispError::TypeError { expected: "filename string", actual: other.to_string() }),
        };

        if !filename.ends_with(".lsp") && !filename.ends_with(".lisp") && !Path::new(&filename).exists() {
            let with_ext = format!("{}.lsp", filename);
            if Path::new(&with_ext).exists() {
                filename = with_ext;
            }
        }

        match std::fs::read(&filename).map(|b| decode_lsp_bytes(&b)) {
            Ok(code) => crate::eval_file(&code, &filename, env_rc),
            Err(e) => {
                if args.len() == 2 {
                    Ok(args[1].clone())
                } else {
                    Err(LispError::Io(format!("Cannot load file '{}': {}", filename, e)))
                }
            }
        }
    });

    // `(findtrustedfile filename)`: delegates to the active `FINDFILE` binding (host-aware when
    // running inside OpenCAD Studio) so trusted-path lookups resolve identically.
    env.def_subr("FINDTRUSTEDFILE", |args, env_rc| {
        if args.len() != 1 {
            return Err(LispError::WrongArgCount { expected: "1 (filename)", actual: args.len() });
        }
        let find_fn = env_rc.borrow().get(&crate::ast::Symbol::new("FINDFILE"));
        if let Some(f) = find_fn {
            return crate::eval::apply(&f, args, env_rc);
        }
        Ok(Value::Nil)
    });

    // `(vl-load-all filename)`: loads a LISP file into the active environment (using `FINDFILE`
    // and `LOAD` so host search paths and encodings apply) and returns `nil`.
    env.def_subr("VL-LOAD-ALL", |args, env_rc| {
        if args.len() != 1 {
            return Err(LispError::WrongArgCount { expected: "1 (filename)", actual: args.len() });
        }
        let filename = match &args[0] {
            Value::Str(s) => s.clone(),
            other => {
                return Err(LispError::TypeError {
                    expected: "filename string",
                    actual: other.to_string(),
                })
            }
        };
        let find_fn = env_rc.borrow().get(&crate::ast::Symbol::new("FINDFILE"));
        let resolved = if let Some(find_fn) = find_fn {
            match crate::eval::apply(&find_fn, &[Value::Str(filename.clone())], env_rc) {
                Ok(Value::Str(found)) if !found.is_empty() => found,
                _ if {
                    let lower = filename.to_ascii_lowercase();
                    !lower.ends_with(".lsp") && !lower.ends_with(".lisp")
                } => {
                    let with_ext = format!("{filename}.lsp");
                    match crate::eval::apply(&find_fn, &[Value::Str(with_ext)], env_rc) {
                        Ok(Value::Str(found)) if !found.is_empty() => found,
                        _ => filename,
                    }
                }
                _ => filename,
            }
        } else {
            filename
        };
        let load_fn = env_rc.borrow().get(&crate::ast::Symbol::new("LOAD"));
        if let Some(f) = load_fn {
            crate::eval::apply(&f, &[Value::Str(resolved)], env_rc)?;
            return Ok(Value::Nil);
        }
        Err(LispError::Eval("LOAD is not defined".to_string()))
    });

    // `(autoload filename cmdlist)`: registers lazy `C:<cmd>` stubs in the global environment
    // that load `filename` (via `FINDFILE` + `LOAD`) and invoke the defined command on first call.
    env.def_subr("AUTOLOAD", |args, env_rc| {
        if args.len() != 2 {
            return Err(LispError::WrongArgCount {
                expected: "2 (filename cmdlist)",
                actual: args.len(),
            });
        }
        let filename = match &args[0] {
            Value::Str(s) => s.clone(),
            other => {
                return Err(LispError::TypeError {
                    expected: "filename string",
                    actual: other.to_string(),
                });
            }
        };
        let cmds: Vec<String> = match &args[1] {
            Value::Nil => Vec::new(),
            list @ Value::Cons(_) => {
                let items = list
                    .to_vec()
                    .ok_or_else(|| crate::builtins::list::bad_list(list))?;
                let mut names = Vec::with_capacity(items.len());
                for item in items {
                    match item {
                        Value::Str(s) => names.push(s),
                        other => {
                            return Err(LispError::TypeError {
                                expected: "string",
                                actual: other.to_string(),
                            });
                        }
                    }
                }
                names
            }
            other => {
                return Err(LispError::TypeError {
                    expected: "list of command name strings",
                    actual: other.to_string(),
                });
            }
        };
        // Find the root (global) environment.
        let mut root = env_rc.clone();
        loop {
            let parent = root.borrow().parent.clone();
            match parent {
                Some(p) => root = p,
                None => break,
            }
        }
        for cmd in cmds {
            let upper = cmd.to_ascii_uppercase();
            let sym_name = if upper.starts_with("C:") {
                upper
            } else {
                format!("C:{upper}")
            };
            let sym = crate::ast::Symbol::new(&sym_name);
            let file_for_stub = filename.clone();
            let sym_name_for_stub = sym_name.clone();
            root.borrow_mut().def_subr(sym.as_str(), move |call_args, call_env| {
                let mut top = call_env.clone();
                loop {
                    let parent = top.borrow().parent.clone();
                    match parent {
                        Some(p) => top = p,
                        None => break,
                    }
                }
                let prev = top.borrow().get(&sym);
                top.borrow_mut().set_local(sym, Value::Nil);
                let load_fn = call_env.borrow().get(&crate::ast::Symbol::new("LOAD"));
                let Some(load_fn) = load_fn else {
                    if let Some(p) = prev {
                        top.borrow_mut().set_local(sym, p);
                    }
                    return Err(LispError::Eval("LOAD is not defined".to_string()));
                };
                if let Err(err) = crate::eval::apply(
                    &load_fn,
                    &[Value::Str(file_for_stub.clone())],
                    call_env,
                ) {
                    if let Some(p) = prev {
                        top.borrow_mut().set_local(sym, p);
                    }
                    return Err(err);
                }
                let loaded = call_env.borrow().get(&sym);
                match loaded {
                    Some(func) if !func.is_nil() => {
                        crate::eval::apply(&func, call_args, call_env)
                    }
                    _ => {
                        if let Some(p) = prev {
                            top.borrow_mut().set_local(sym, p);
                        }
                        Err(LispError::Eval(format!(
                            "autoload: '{file_for_stub}' did not define {sym_name_for_stub}"
                        )))
                    }
                }
            });
            // Bound again as DEFUN binds it, so that the command can be typed.
            let stub = root.borrow().get(&sym);
            if let Some(stub) = stub {
                crate::env::Env::setq(&root, sym, stub);
            }
        }
        Ok(Value::Nil)
    });

    env.def_subr("READ-CHAR", |args, _| {
        if args.len() > 1 {
            return Err(LispError::WrongArgCount { expected: "0 or 1 ([file-descriptor])", actual: args.len() });
        }
        if args.len() == 1 {
            match &args[0] {
                Value::File(fh) => {
                    let fd = fh.id();
                    with_file_table(|table| {
                        if let Some(FileStream::Reader(reader)) = table.get_mut(&fd) {
                            let mut buf = [0u8; 1];
                            match reader.read(&mut buf) {
                                Ok(0) => Ok(Value::Nil), // EOF
                                // CR LF reads as one line feed, as in text mode.
                                Ok(_) if buf[0] == b'\r' && reader.fill_buf().map_or(false, |b| b.first() == Some(&b'\n')) => {
                                    reader.consume(1);
                                    Ok(Value::Int(10))
                                }
                                Ok(_) => Ok(Value::Int(buf[0] as i64)),
                                Err(e) => Err(LispError::Io(format!("read-char error: {}", e))),
                            }
                        } else {
                            Err(LispError::Io(format!("Invalid file descriptor for reading: {}", fd)))
                        }
                    })
                }
                Value::Nil => {
                    let mut buf = [0u8; 1];
                    let mut stdin = io::stdin().lock();
                    match stdin.read(&mut buf) {
                        Ok(0) => Ok(Value::Nil),
                        Ok(_) => Ok(Value::Int(buf[0] as i64)),
                        Err(e) => Err(LispError::Io(format!("read-char error: {}", e))),
                    }
                }
                other => Err(LispError::TypeError { expected: "file descriptor or nil", actual: other.to_string() }),
            }
        } else {
            let mut buf = [0u8; 1];
            let mut stdin = io::stdin().lock();
            match stdin.read(&mut buf) {
                Ok(0) => Ok(Value::Nil),
                Ok(_) => Ok(Value::Int(buf[0] as i64)),
                Err(e) => Err(LispError::Io(format!("read-char error: {}", e))),
            }
        }
    });

    env.def_subr("WRITE-CHAR", |args, _| {
        if args.is_empty() || args.len() > 2 {
            return Err(LispError::WrongArgCount { expected: "1 or 2 (char-code [file-descriptor])", actual: args.len() });
        }
        let raw_code = match &args[0] {
            Value::Int(n) => *n,
            other => return Err(LispError::TypeError { expected: "integer char code", actual: other.to_string() }),
        };
        if raw_code == 0 {
            write_to_dest(args.get(1), "", &[], "write-char")?;
            return Ok(Value::Int(0));
        }
        let ch = u32::try_from(raw_code)
            .ok()
            .and_then(char::from_u32)
            .ok_or_else(|| LispError::Eval(format!("bad argument value: character code {raw_code}")))?;
        let mut utf8_buf = [0u8; 4];
        let s = ch.encode_utf8(&mut utf8_buf);
        let file_bytes: &[u8] = if ch == '\n' && cfg!(windows) {
            b"\r\n"
        } else {
            s.as_bytes()
        };
        write_to_dest(args.get(1), s, file_bytes, "write-char")?;
        Ok(Value::Int(raw_code))
    });

    // setcfg / getcfg: values under "AppData/..." kept for the session. Other sections are not
    // the script's (nil); a key never set reads as "".
    env.def_subr("SETCFG", |args, _| {
        if args.len() != 2 {
            return Err(LispError::WrongArgCount { expected: "2", actual: args.len() });
        }
        let (key, val) = match (&args[0], &args[1]) {
            (Value::Str(k), Value::Str(v)) => (k, v),
            (Value::Str(_), other) | (other, _) => {
                return Err(LispError::TypeError { expected: "string", actual: other.to_string() })
            }
        };
        let Some(key) = cfg_key(key) else { return Ok(Value::Nil) };
        CFG.with(|c| c.borrow_mut().insert(key, val.clone()));
        Ok(Value::Str(val.clone()))
    });

    env.def_subr("GETCFG", |args, _| {
        if args.len() != 1 {
            return Err(LispError::WrongArgCount { expected: "1", actual: args.len() });
        }
        let Value::Str(key) = &args[0] else {
            return Err(LispError::TypeError { expected: "string", actual: args[0].to_string() });
        };
        let Some(key) = cfg_key(key) else { return Ok(Value::Nil) };
        Ok(Value::Str(CFG.with(|c| c.borrow().get(&key).cloned()).unwrap_or_default()))
    });

    env.def_subr("GETENV", |args, _| {
        if args.len() != 1 {
            return Err(LispError::WrongArgCount { expected: "1 (varname)", actual: args.len() });
        }
        let var_name = match &args[0] {
            Value::Str(s) => s,
            other => return Err(LispError::TypeError { expected: "string variable name", actual: other.to_string() }),
        };
        match get_env_var(var_name) {
            Some(val) => Ok(Value::Str(val)),
            None => Ok(Value::Nil),
        }
    });

    env.def_subr("SETENV", |args, _| {
        if args.len() != 2 {
            return Err(LispError::WrongArgCount { expected: "2 (varname value)", actual: args.len() });
        }
        let var_name = match &args[0] {
            Value::Str(s) => s,
            other => return Err(LispError::TypeError { expected: "string variable name", actual: other.to_string() }),
        };
        let val = match &args[1] {
            Value::Str(s) => s,
            other => return Err(LispError::TypeError { expected: "string value", actual: other.to_string() }),
        };
        if var_name.is_empty() || var_name.contains(['=', '\0']) || val.contains('\0') {
            return Err(LispError::Eval(format!(
                "invalid environment variable name or value: {:?}",
                var_name
            )));
        }
        let mut guard = LISP_ENV_VARS.lock().unwrap_or_else(|e| e.into_inner());
        let map = guard.get_or_insert_with(HashMap::new);
        map.insert(var_name.clone(), val.clone());
        Ok(Value::Str(val.clone()))
    });

    // `(startapp appcmd [file])`: start a program (found on PATH when not a
    // full path), opening `file` with it. A positive integer (the process id)
    // when it started, nil when it did not.
    env.def_subr("STARTAPP", |args, _| {
        if !(1..=2).contains(&args.len()) {
            return Err(LispError::WrongArgCount { expected: "1 or 2 (appcmd [file])", actual: args.len() });
        }
        let mut words = Vec::new();
        for arg in args {
            match arg {
                Value::Str(s) => words.push(s.clone()),
                other => return Err(LispError::TypeError { expected: "string", actual: other.to_string() }),
            }
        }
        let mut command = std::process::Command::new(words[0].trim());
        command.args(&words[1..]);
        Ok(match command.spawn() {
            Ok(mut child) => {
                let id = child.id().max(1);
                // Reap it when it ends, so it leaves no zombie behind.
                std::thread::spawn(move || child.wait());
                Value::Int(i64::from(id))
            }
            Err(_) => Value::Nil,
        })
    });
}

#[cfg(test)]
mod ansi_tests {
    #[test]
    fn greek_ansi_source_decodes_with_its_code_page() {
        // "Δώσε" saved as ANSI on a Greek system (#5188).
        let text = super::code_page_encoding(1253).unwrap().decode_without_bom_handling(b"\xC4\xFE\xF3\xE5").0;
        assert_eq!(text, "Δώσε");
    }
}
