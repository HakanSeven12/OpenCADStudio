//! Native OS spell-checker abstraction supporting Windows, macOS, and Linux.
//!
//! - **Windows**: Windows 8+ native Spell Checking API (`ISpellChecker` via COM).
//! - **macOS**: Apple AppKit `NSSpellChecker` via Objective-C.
//! - **Linux**: Standard system dictionary wordlists (`/usr/share/hunspell`, `/usr/share/myspell`,
//!   `/usr/share/dict`) and Hunspell / Aspell pipe integration.
//! - **Other**: Graceful no-op fallback.

/// Unified system spell checker handle.
pub struct SystemSpeller {
    backend: Backend,
    language: String,
}

enum Backend {
    #[cfg(target_os = "windows")]
    Windows(windows_impl::WindowsSpeller),
    #[cfg(target_os = "macos")]
    Mac(macos_impl::MacSpeller),
    #[cfg(target_os = "linux")]
    Linux(linux_impl::LinuxSpeller),
    Fallback(fallback_impl::FallbackSpeller),
}

impl SystemSpeller {
    /// Create a system speller for the given BCP-47 language tag (e.g. "fr-FR", "en-US", "de-DE", "es-ES"),
    /// or default to the host system's UI locale.
    pub fn new(requested_lang: Option<&str>) -> Self {
        let lang = normalize_language_tag(requested_lang);

        #[cfg(target_os = "windows")]
        {
            if let Some(win_speller) = windows_impl::WindowsSpeller::new(&lang) {
                let actual_lang = win_speller.language().to_string();
                return Self {
                    backend: Backend::Windows(win_speller),
                    language: actual_lang,
                };
            }
        }

        #[cfg(target_os = "macos")]
        {
            if let Some(mac_speller) = macos_impl::MacSpeller::new(&lang) {
                let actual_lang = mac_speller.language().to_string();
                return Self {
                    backend: Backend::Mac(mac_speller),
                    language: actual_lang,
                };
            }
        }

        #[cfg(target_os = "linux")]
        {
            if let Some(linux_speller) = linux_impl::LinuxSpeller::new(&lang) {
                let actual_lang = linux_speller.language().to_string();
                return Self {
                    backend: Backend::Linux(linux_speller),
                    language: actual_lang,
                };
            }
        }

        Self {
            backend: Backend::Fallback(fallback_impl::FallbackSpeller),
            language: lang,
        }
    }

    /// Whether a native system spell-checker is active and available.
    pub fn is_available(&self) -> bool {
        match &self.backend {
            #[cfg(target_os = "windows")]
            Backend::Windows(_) => true,
            #[cfg(target_os = "macos")]
            Backend::Mac(_) => true,
            #[cfg(target_os = "linux")]
            Backend::Linux(l) => l.is_available(),
            Backend::Fallback(_) => false,
        }
    }

    /// Returns the active backend name ("windows", "macos", "linux_system", or "none").
    pub fn backend_name(&self) -> &'static str {
        match &self.backend {
            #[cfg(target_os = "windows")]
            Backend::Windows(_) => "windows",
            #[cfg(target_os = "macos")]
            Backend::Mac(_) => "macos",
            #[cfg(target_os = "linux")]
            Backend::Linux(_) => "linux_system",
            Backend::Fallback(_) => "none",
        }
    }

    /// The active language tag (e.g. "fr-FR", "en-US").
    pub fn language(&self) -> &str {
        &self.language
    }

    /// Check if a word is spelled correctly according to the system spell-checker.
    ///
    /// Returns `(is_correct, suggestions)`.
    /// When `is_correct` is false, `suggestions` contains system-suggested corrections.
    #[cfg_attr(
        not(any(target_os = "windows", target_os = "macos", target_os = "linux")),
        allow(unused_variables)
    )]
    pub fn check_word(&self, word: &str, want_suggestions: bool) -> (bool, Vec<String>) {
        if word.trim().is_empty() {
            return (true, Vec::new());
        }

        match &self.backend {
            #[cfg(target_os = "windows")]
            Backend::Windows(w) => w.check_word(word, want_suggestions),
            #[cfg(target_os = "macos")]
            Backend::Mac(m) => m.check_word(word, want_suggestions),
            #[cfg(target_os = "linux")]
            Backend::Linux(l) => l.check_word(word, want_suggestions),
            Backend::Fallback(_) => (true, Vec::new()),
        }
    }
}

fn normalize_language_tag(input: Option<&str>) -> String {
    let raw: String = match input {
        Some(s) if !s.trim().is_empty() => s.trim().to_string(),
        _ => {
            #[cfg(target_os = "windows")]
            {
                let mut buf = [0u16; 85];
                // SAFETY: `buf` is a live, writable buffer of the 85 code units
                // the call is told it may write.
                let n = unsafe { windows_impl::GetUserDefaultLocaleName(buf.as_mut_ptr(), 85) };
                if n > 1 {
                    String::from_utf16_lossy(&buf[..(n - 1) as usize])
                } else {
                    "en-US".to_string()
                }
            }
            #[cfg(not(target_os = "windows"))]
            {
                if let Ok(lang) = std::env::var("LANG").or_else(|_| std::env::var("LC_ALL")) {
                    let cleaned = lang.split('.').next().unwrap_or("").replace('_', "-");
                    if !cleaned.is_empty() {
                        cleaned
                    } else {
                        "en-US".to_string()
                    }
                } else {
                    "en-US".to_string()
                }
            }
        }
    };

    let lower = raw.to_lowercase();
    match lower.as_str() {
        "fr" | "french" | "francais" | "français" => "fr-FR".to_string(),
        "en" | "english" => "en-US".to_string(),
        "de" | "german" | "deutsch" => "de-DE".to_string(),
        "es" | "spanish" | "espanol" | "español" => "es-ES".to_string(),
        "it" | "italian" | "italiano" => "it-IT".to_string(),
        _ if is_language_tag(&raw) => raw.to_string(),
        // The tag names dictionary files (`<tag>.dic` in the system
        // dictionary folders) and is handed to `hunspell -d`, so a path
        // (`/home/x/notes`, `../../etc/passwd`) or an option must never get
        // that far: anything that is not a tag falls back.
        _ => "en-US".to_string(),
    }
}

/// A language tag as BCP-47 and locale names write it (`en-US`, `de_DE`,
/// `sr-Latn-RS`): a letter, then letters, digits, `-` or `_`.
fn is_language_tag(tag: &str) -> bool {
    tag.len() <= 35
        && tag.starts_with(|c: char| c.is_ascii_alphabetic())
        && tag
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

#[cfg(test)]
mod tag_tests {
    use super::normalize_language_tag;

    #[test]
    fn only_language_tags_reach_the_dictionaries() {
        assert_eq!(normalize_language_tag(Some("nl-NL")), "nl-NL");
        assert_eq!(normalize_language_tag(Some(" de_DE ")), "de_DE");
        assert_eq!(normalize_language_tag(Some("french")), "fr-FR");
        for odd in [
            "/etc/passwd",
            "../../etc/passwd",
            "-d",
            "en US",
            "nl/../x",
            "C:\\dict",
        ] {
            assert_eq!(normalize_language_tag(Some(odd)), "en-US", "{odd}");
        }
    }
}

/// Validate and normalize a Hunspell dictionary tag to `[A-Za-z0-9_]{1,32}`
/// (rejecting empty values, leading `-` flags, path traversal, and control chars).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn sanitize_hunspell_lang(lang: &str) -> Option<String> {
    if lang.is_empty() || lang.len() > 32 || lang.starts_with('-') {
        return None;
    }
    if !lang
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return None;
    }
    Some(lang.replace('-', "_"))
}

/// Strip control characters (`\r`, `\n`, `\0`, etc.) from a word before sending
/// it over the line-oriented Hunspell pipe protocol.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn sanitize_hunspell_word(word: &str) -> Option<String> {
    let cleaned: String = word.chars().filter(|c| !c.is_control()).collect();
    let trimmed = cleaned.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

// ============================================================================
// Windows Backend: Win32 Spell Checking API (ISpellChecker via COM)
// ============================================================================
#[cfg(target_os = "windows")]
pub(crate) mod windows_impl {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;

    type HRESULT = i32;
    type BOOL = i32;

    #[repr(C)]
    struct GUID {
        data1: u32,
        data2: u16,
        data3: u16,
        data4: [u8; 8],
    }

    const CLSID_SPELL_CHECKER_FACTORY: GUID = GUID {
        data1: 0x7ab36653,
        data2: 0x1796,
        data3: 0x484b,
        data4: [0xbd, 0xfa, 0xe7, 0x4f, 0x1d, 0xb7, 0xc1, 0xdc],
    };

    const IID_ISPELL_CHECKER_FACTORY: GUID = GUID {
        data1: 0x8e018a9d,
        data2: 0x2415,
        data3: 0x4677,
        data4: [0xbf, 0x08, 0x79, 0x4e, 0xa6, 0x1f, 0x94, 0xbb],
    };

    #[repr(C)]
    struct ISpellCheckerFactoryVtbl {
        query_interface:
            unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
        add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
        release: unsafe extern "system" fn(*mut c_void) -> u32,
        get_supported_languages:
            unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
        is_supported: unsafe extern "system" fn(*mut c_void, *const u16, *mut BOOL) -> HRESULT,
        create_spell_checker:
            unsafe extern "system" fn(*mut c_void, *const u16, *mut *mut c_void) -> HRESULT,
    }

    #[repr(C)]
    struct ISpellCheckerVtbl {
        query_interface:
            unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
        add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
        release: unsafe extern "system" fn(*mut c_void) -> u32,
        get_language_tag: unsafe extern "system" fn(*mut c_void, *mut *mut u16) -> HRESULT,
        check: unsafe extern "system" fn(*mut c_void, *const u16, *mut *mut c_void) -> HRESULT,
        suggest: unsafe extern "system" fn(*mut c_void, *const u16, *mut *mut c_void) -> HRESULT,
        add: unsafe extern "system" fn(*mut c_void, *const u16) -> HRESULT,
        ignore: unsafe extern "system" fn(*mut c_void, *const u16) -> HRESULT,
        auto_correct: unsafe extern "system" fn(*mut c_void, *const u16, *const u16) -> HRESULT,
        get_option_value: unsafe extern "system" fn(*mut c_void, *const u16, *mut u8) -> HRESULT,
        get_option_ids: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
        get_id: unsafe extern "system" fn(*mut c_void, *mut *mut u16) -> HRESULT,
        get_localized_name: unsafe extern "system" fn(*mut c_void, *mut *mut u16) -> HRESULT,
    }

    #[repr(C)]
    struct IEnumSpellingErrorVtbl {
        query_interface:
            unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
        add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
        release: unsafe extern "system" fn(*mut c_void) -> u32,
        next: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    }

    #[repr(C)]
    struct ISpellingErrorVtbl {
        query_interface:
            unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
        add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
        release: unsafe extern "system" fn(*mut c_void) -> u32,
        get_start_index: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT,
        get_length: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT,
        get_corrective_action: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT,
        get_replacement: unsafe extern "system" fn(*mut c_void, *mut *mut u16) -> HRESULT,
    }

    #[repr(C)]
    struct IEnumStringVtbl {
        query_interface:
            unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
        add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
        release: unsafe extern "system" fn(*mut c_void) -> u32,
        next: unsafe extern "system" fn(*mut c_void, u32, *mut *mut u16, *mut u32) -> HRESULT,
    }

    #[link(name = "ole32")]
    extern "system" {
        fn CoInitializeEx(pv_reserved: *const c_void, dw_co_init: u32) -> HRESULT;
        fn CoUninitialize();
        fn CoCreateInstance(
            rclsid: *const GUID,
            p_unk_outer: *mut c_void,
            dw_cls_context: u32,
            riid: *const GUID,
            ppv: *mut *mut c_void,
        ) -> HRESULT;
        fn CoTaskMemFree(pv: *mut c_void);
    }

    #[link(name = "kernel32")]
    extern "system" {
        pub fn GetUserDefaultLocaleName(lp_locale_name: *mut u16, cch_locale_name: i32) -> i32;
    }

    fn to_wide(s: &str) -> Vec<u16> {
        std::ffi::OsStr::new(s)
            .encode_wide()
            .chain(Some(0))
            .collect()
    }

    /// Copies a string that COM allocated and frees it.
    ///
    /// # Safety
    ///
    /// `ptr` is null, or a NUL-terminated wide string from the COM task
    /// allocator that nothing else owns: it is freed here.
    unsafe fn from_wide_ptr(ptr: *mut u16) -> String {
        const MAX_WIDE_LEN: usize = 4096;
        if ptr.is_null() {
            return String::new();
        }
        let mut len = 0;
        while len < MAX_WIDE_LEN && *ptr.add(len) != 0 {
            len += 1;
        }
        let slice = std::slice::from_raw_parts(ptr, len);
        let s = String::from_utf16_lossy(slice);
        CoTaskMemFree(ptr as *mut c_void);
        s
    }

    pub struct WindowsSpeller {
        checker_obj: *mut c_void,
        language: String,
        com_initialized: bool,
    }

    impl WindowsSpeller {
        pub fn new(lang_tag: &str) -> Option<Self> {
            const COINIT_MULTITHREADED: u32 = 0;
            const S_OK: HRESULT = 0;
            const S_FALSE: HRESULT = 1;
            const RPC_E_CHANGED_MODE: HRESULT = 0x8001_0106u32 as i32;
            // SAFETY: COM initialization, factory creation, and interface cleanup
            // follow Windows COM lifetime rules; every non-null interface pointer
            // is checked and released on all paths.
            unsafe {
                // COINIT_MULTITHREADED (0): the spell-checker can be used from
                // worker threads. Each successful initialization is balanced
                // after its COM interfaces are released; the shared MTA remains
                // alive while another initialized thread still uses it.
                let hr_init = CoInitializeEx(std::ptr::null(), COINIT_MULTITHREADED);
                if hr_init != S_OK && hr_init != S_FALSE && hr_init != RPC_E_CHANGED_MODE {
                    return None;
                }
                let com_initialized = hr_init == S_OK || hr_init == S_FALSE;

                let mut factory_obj: *mut c_void = std::ptr::null_mut();
                let hr = CoCreateInstance(
                    &CLSID_SPELL_CHECKER_FACTORY,
                    std::ptr::null_mut(),
                    1, // CLSCTX_INPROC_SERVER
                    &IID_ISPELL_CHECKER_FACTORY,
                    &mut factory_obj,
                );
                if hr != 0 || factory_obj.is_null() {
                    if !factory_obj.is_null() {
                        let factory_vtbl = *(factory_obj as *const *const ISpellCheckerFactoryVtbl);
                        ((*factory_vtbl).release)(factory_obj);
                    }
                    if com_initialized {
                        CoUninitialize();
                    }
                    return None;
                }

                let factory_vtbl = *(factory_obj as *const *const ISpellCheckerFactoryVtbl);

                // Try requested language, then fallback languages
                let mut candidates = vec![lang_tag.to_string()];
                if !candidates.contains(&"en-US".to_string()) {
                    candidates.push("en-US".to_string());
                }

                let mut chosen_checker = None;
                let mut chosen_lang = String::new();

                for candidate in candidates {
                    let wide_cand = to_wide(&candidate);
                    let mut supported: BOOL = 0;
                    let hr_supp = ((*factory_vtbl).is_supported)(
                        factory_obj,
                        wide_cand.as_ptr(),
                        &mut supported,
                    );
                    if hr_supp == 0 && supported != 0 {
                        let mut checker_obj: *mut c_void = std::ptr::null_mut();
                        let hr_create = ((*factory_vtbl).create_spell_checker)(
                            factory_obj,
                            wide_cand.as_ptr(),
                            &mut checker_obj,
                        );
                        if hr_create == 0 && !checker_obj.is_null() {
                            chosen_checker = Some(checker_obj);
                            chosen_lang = candidate;
                            break;
                        }
                    }
                }

                ((*factory_vtbl).release)(factory_obj);

                match chosen_checker {
                    Some(checker_obj) => Some(Self {
                        checker_obj,
                        language: chosen_lang,
                        com_initialized,
                    }),
                    None => {
                        if com_initialized {
                            CoUninitialize();
                        }
                        None
                    }
                }
            }
        }

        pub fn language(&self) -> &str {
            &self.language
        }

        pub fn check_word(&self, word: &str, want_suggestions: bool) -> (bool, Vec<String>) {
            if self.checker_obj.is_null() {
                return (true, Vec::new());
            }

            // SAFETY: `checker_obj` is the non-null ISpellChecker that `new`
            // created and `self` holds a reference to, so its vtable stays
            // valid. Every string passed in is NUL-terminated by `to_wide` and
            // outlives its call; the enumerator is checked for null and
            // released once, and each string it gives is owned by
            // `from_wide_ptr`, which frees it.
            unsafe {
                let checker_vtbl = *(self.checker_obj as *const *const ISpellCheckerVtbl);
                let wide_text = to_wide(word);

                let has_err_exact = has_spelling_error(checker_vtbl, self.checker_obj, &wide_text);

                let is_all_caps =
                    word.chars().any(char::is_alphabetic) && word == word.to_uppercase();

                let mut is_misspelled = has_err_exact;

                // Windows spellcheck by default ignores all-caps words (to avoid flagging acronyms).
                // In CAD drawings, virtually all text is uppercase (e.g. CIRTUITS, VANNE).
                // If it wasn't flagged in all-caps, test its lowercase form to check if it's a real word.
                if !is_misspelled && is_all_caps {
                    let lower = word.to_lowercase();
                    let wide_lower = to_wide(&lower);
                    if has_spelling_error(checker_vtbl, self.checker_obj, &wide_lower) {
                        is_misspelled = true;
                    }
                }

                let mut suggestions = Vec::new();
                if is_misspelled && want_suggestions {
                    // Query suggestions for word and/or its lowercase counterpart
                    let mut enum_str: *mut c_void = std::ptr::null_mut();
                    let target_wide = if is_all_caps {
                        to_wide(&word.to_lowercase())
                    } else {
                        wide_text.clone()
                    };

                    if ((*checker_vtbl).suggest)(
                        self.checker_obj,
                        target_wide.as_ptr(),
                        &mut enum_str,
                    ) == 0
                        && !enum_str.is_null()
                    {
                        let enum_vtbl = *(enum_str as *const *const IEnumStringVtbl);
                        loop {
                            let mut str_ptr: *mut u16 = std::ptr::null_mut();
                            let mut fetched: u32 = 0;
                            if ((*enum_vtbl).next)(enum_str, 1, &mut str_ptr, &mut fetched) != 0
                                || fetched == 0
                            {
                                break;
                            }
                            let s = from_wide_ptr(str_ptr);
                            if !s.is_empty() {
                                // Match uppercase if original word was uppercase
                                let final_s = if is_all_caps { s.to_uppercase() } else { s };
                                if !suggestions.contains(&final_s) {
                                    suggestions.push(final_s);
                                }
                            }
                            if suggestions.len() >= 5 {
                                break;
                            }
                        }
                        ((*enum_vtbl).release)(enum_str);
                    }
                }

                (!is_misspelled, suggestions)
            }
        }
    }

    /// Whether the checker reports an error in `wide_text`.
    ///
    /// # Safety
    ///
    /// `checker_obj` is a live ISpellChecker, `checker_vtbl` is its vtable and
    /// `wide_text` ends with a NUL.
    unsafe fn has_spelling_error(
        checker_vtbl: *const ISpellCheckerVtbl,
        checker_obj: *mut c_void,
        wide_text: &[u16],
    ) -> bool {
        let mut errors_obj: *mut c_void = std::ptr::null_mut();
        let hr_check = ((*checker_vtbl).check)(checker_obj, wide_text.as_ptr(), &mut errors_obj);
        let mut has_error = false;
        if hr_check == 0 && !errors_obj.is_null() {
            let enum_vtbl = *(errors_obj as *const *const IEnumSpellingErrorVtbl);
            let mut err_item: *mut c_void = std::ptr::null_mut();
            if ((*enum_vtbl).next)(errors_obj, &mut err_item) == 0 && !err_item.is_null() {
                has_error = true;
                ((*(*(err_item as *const *const ISpellingErrorVtbl))).release)(err_item);
            }
            ((*enum_vtbl).release)(errors_obj);
        }
        has_error
    }

    impl Drop for WindowsSpeller {
        fn drop(&mut self) {
            if !self.checker_obj.is_null() {
                // SAFETY: `checker_obj` is a non-null ISpellChecker, and this is
                // the one release of the reference `new` took.
                unsafe {
                    let vtbl = *(self.checker_obj as *const *const ISpellCheckerVtbl);
                    ((*vtbl).release)(self.checker_obj);
                }
            }
            if self.com_initialized {
                // SAFETY: balances the successful CoInitializeEx in `new`; the
                // checker is already released.
                unsafe { CoUninitialize() };
            }
        }
    }
}

// ============================================================================
// macOS Backend: NSSpellChecker via AppKit
// ============================================================================
#[cfg(target_os = "macos")]
pub(crate) mod macos_impl {
    use objc2::msg_send;
    use objc2::rc::{autoreleasepool, Retained};
    use objc2::runtime::{AnyClass, AnyObject};
    use objc2_foundation::NSString;

    pub struct MacSpeller {
        checker: Retained<AnyObject>,
        language: String,
    }

    fn as_nsstring(obj: *mut AnyObject, ns_string_cls: Option<&AnyClass>) -> Option<String> {
        let cls = ns_string_cls?;
        if obj.is_null() {
            return None;
        }
        // SAFETY: `obj` is non-null inside an active autorelease pool; we verify
        // its runtime Objective-C class via `isKindOfClass:` before casting.
        let is_str: bool = unsafe { msg_send![obj, isKindOfClass: cls] };
        if !is_str {
            return None;
        }
        // SAFETY: Checked `isKindOfClass: NSString` above.
        let ns: &NSString = unsafe { &*(obj.cast::<NSString>()) };
        Some(ns.to_string())
    }

    impl MacSpeller {
        pub fn new(lang_tag: &str) -> Option<Self> {
            autoreleasepool(|_| {
                let cls = AnyClass::get("NSSpellChecker")?;
                // SAFETY: `sharedSpellChecker` returns the singleton `NSSpellChecker`
                // object (or null), retained via `Retained::retain` below.
                let checker_raw: *mut AnyObject = unsafe { msg_send![cls, sharedSpellChecker] };
                if checker_raw.is_null() {
                    return None;
                }
                // SAFETY: `checker_raw` is a non-null Objective-C object inside the pool.
                let checker = unsafe { Retained::retain(checker_raw) }?;

                let ns_lang = NSString::from_str(lang_tag);
                // SAFETY: `checker` is a retained `NSSpellChecker` and `ns_lang` is valid.
                let ok: bool = unsafe { msg_send![&*checker, setLanguage: &*ns_lang] };
                let actual_lang = if ok {
                    lang_tag.to_string()
                } else {
                    // SAFETY: `checker` returns an `NSString*` or null for `language`.
                    let cur_lang: *mut AnyObject = unsafe { msg_send![&*checker, language] };
                    as_nsstring(cur_lang, AnyClass::get("NSString"))
                        .unwrap_or_else(|| lang_tag.to_string())
                };

                Some(Self {
                    checker,
                    language: actual_lang,
                })
            })
        }

        pub fn language(&self) -> &str {
            &self.language
        }

        pub fn check_word(&self, word: &str, want_suggestions: bool) -> (bool, Vec<String>) {
            if word.is_empty() {
                return (true, Vec::new());
            }

            autoreleasepool(|_| {
                let is_all_caps =
                    word.chars().any(char::is_alphabetic) && word == word.to_uppercase();

                let ns_word = NSString::from_str(word);
                // SAFETY: `self.checker` is a retained `NSSpellChecker`; `ns_word` is valid.
                let range: objc2_foundation::NSRange = unsafe {
                    msg_send![
                        &*self.checker,
                        checkSpellingOfString: &*ns_word,
                        startingAt: 0isize,
                        language: std::ptr::null::<AnyObject>(),
                        wrap: false,
                        inSpellDocumentWithTag: 0isize,
                        wordCount: std::ptr::null_mut::<isize>()
                    ]
                };

                let mut is_misspelled = range.length > 0;

                // Also check lowercase if all-caps
                if !is_misspelled && is_all_caps {
                    let lower = word.to_lowercase();
                    let ns_lower = NSString::from_str(&lower);
                    // SAFETY: Same retained `NSSpellChecker` receiver and valid `NSString`.
                    let range_lower: objc2_foundation::NSRange = unsafe {
                        msg_send![
                            &*self.checker,
                            checkSpellingOfString: &*ns_lower,
                            startingAt: 0isize,
                            language: std::ptr::null::<AnyObject>(),
                            wrap: false,
                            inSpellDocumentWithTag: 0isize,
                            wordCount: std::ptr::null_mut::<isize>()
                        ]
                    };
                    if range_lower.length > 0 {
                        is_misspelled = true;
                    }
                }

                let mut suggestions = Vec::new();
                if is_misspelled && want_suggestions {
                    let target_str = if is_all_caps {
                        word.to_lowercase()
                    } else {
                        word.to_string()
                    };
                    let ns_target = NSString::from_str(&target_str);
                    let word_len = target_str.encode_utf16().count();
                    let r = objc2_foundation::NSRange {
                        location: 0,
                        length: word_len,
                    };
                    // SAFETY: `guessesForWordRange:inString:...` returns an `NSArray*`
                    // of `NSString*` objects scoped to the enclosing autorelease pool.
                    let arr: *mut AnyObject = unsafe {
                        msg_send![
                            &*self.checker,
                            guessesForWordRange: r,
                            inString: &*ns_target,
                            language: std::ptr::null::<AnyObject>(),
                            inSpellDocumentWithTag: 0isize
                        ]
                    };
                    if !arr.is_null() {
                        let ns_string_cls = AnyClass::get("NSString");
                        // SAFETY: `arr` is non-null `NSArray` scoped to the pool.
                        let count: usize = unsafe { msg_send![arr, count] };
                        for i in 0..count.min(5) {
                            // SAFETY: `i < count`.
                            let item: *mut AnyObject = unsafe { msg_send![arr, objectAtIndex: i] };
                            if let Some(mut s) = as_nsstring(item, ns_string_cls) {
                                if is_all_caps {
                                    s = s.to_uppercase();
                                }
                                suggestions.push(s);
                            }
                        }
                    }
                }

                (!is_misspelled, suggestions)
            })
        }
    }
}

// ============================================================================
// Linux Backend: System Dictionaries & Hunspell / Aspell
// ============================================================================
#[cfg(target_os = "linux")]
pub(crate) mod linux_impl {
    use std::collections::HashSet;
    use std::path::Path;

    const LINUX_DICT_DIRS: &[&str] = &[
        "/usr/share/hunspell",
        "/usr/share/myspell",
        "/usr/share/myspell/dicts",
        "/var/lib/dictionaries-common/hunspell_dic",
        "/usr/share/dict",
    ];

    pub struct LinuxSpeller {
        words: HashSet<String>,
        language: String,
        has_cli_tool: bool,
    }

    impl LinuxSpeller {
        pub fn new(lang_tag: &str) -> Option<Self> {
            let safe_lang = super::sanitize_hunspell_lang(lang_tag)?;
            let mut words = HashSet::new();
            let mut found_any = false;

            // Search system directories for .dic or wordlist files matching the validated language tag
            let short_lang = safe_lang.split('_').next().unwrap_or(&safe_lang);
            let candidates = [
                format!("{safe_lang}.dic"),
                format!("{lang_tag}.dic"),
                format!("{short_lang}.dic"),
                "words".to_string(),
                short_lang.to_string(),
            ];

            for dir in LINUX_DICT_DIRS {
                let base = Path::new(dir);
                if !base.is_dir() {
                    continue;
                }
                for candidate in &candidates {
                    let path = base.join(candidate);
                    if path.is_file()
                        && load_wordlist(&path, &mut words) {
                            found_any = true;
                            break;
                        }
                }
                if found_any {
                    break;
                }
            }

            // Only hunspell is ever invoked (`check_via_cli`), so only it
            // counts, and only with a dictionary for the language: without
            // one it answers nothing and every word would pass as correct.
            let has_cli = is_command_in_path("hunspell") && cli_has_dictionary(&safe_lang);

            if !found_any && !has_cli {
                return None;
            }

            Some(Self {
                words,
                language: safe_lang,
                has_cli_tool: has_cli,
            })
        }

        pub fn is_available(&self) -> bool {
            !self.words.is_empty() || self.has_cli_tool
        }

        pub fn language(&self) -> &str {
            &self.language
        }

        pub fn check_word(&self, word: &str, want_suggestions: bool) -> (bool, Vec<String>) {
            let clean = word.trim().to_lowercase();
            if clean.is_empty() {
                return (true, Vec::new());
            }

            if self.words.contains(&clean) {
                return (true, Vec::new());
            }

            // If CLI hunspell is available, fallback to pipe check
            if self.has_cli_tool {
                if let Some((valid, suggs)) = check_via_cli(word, &self.language, want_suggestions)
                {
                    return (valid, suggs);
                }
            }

            // Not in the wordlist and no CLI answer: misspelled when there is
            // a wordlist to judge by, unjudged (accepted) when there is none.
            (self.words.is_empty(), Vec::new())
        }
    }

    fn load_wordlist(path: &Path, words: &mut HashSet<String>) -> bool {
        let Ok(bytes) = std::fs::read(path) else {
            return false;
        };
        // A line that is not UTF-8 is left out, the rest are read.
        for line in bytes.split(|&b| b == b'\n').filter_map(|line| std::str::from_utf8(line).ok()) {
            let entry = line.trim();
            if entry.is_empty() || entry.starts_with('#') {
                continue;
            }
            // Strip Hunspell flags: "word/flags"
            let word_part = entry.split('/').next().unwrap_or(entry).trim();
            if !word_part.is_empty() && !word_part.chars().all(|c| c.is_ascii_digit()) {
                words.insert(word_part.to_lowercase());
            }
        }
        !words.is_empty()
    }

    fn is_command_in_path(cmd: &str) -> bool {
        if let Ok(path_var) = std::env::var("PATH") {
            for dir in std::env::split_paths(&path_var) {
                if dir.join(cmd).is_file() {
                    return true;
                }
            }
        }
        false
    }

    /// Whether hunspell opens a dictionary for `lang`: it exits with an
    /// error when it finds none.
    fn cli_has_dictionary(lang: &str) -> bool {
        use std::process::{Command, Stdio};

        Command::new("hunspell")
            .arg("-d")
            .arg(lang)
            .arg("-a")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    }

    fn check_via_cli(
        word: &str,
        lang: &str,
        want_suggestions: bool,
    ) -> Option<(bool, Vec<String>)> {
        use std::io::Write;
        use std::process::{Command, Stdio};

        let lang_param = super::sanitize_hunspell_lang(lang)?;
        let clean_word = super::sanitize_hunspell_word(word)?;
        let mut child = Command::new("hunspell")
            .arg("-d")
            .arg(&lang_param)
            .arg("-a")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;

        if let Some(mut stdin) = child.stdin.take() {
            let _ = writeln!(stdin, "^{clean_word}");
        }

        let output = child.wait_with_output().ok()?;
        parse_cli_answer(&String::from_utf8_lossy(&output.stdout), want_suggestions)
    }

    /// The verdict in hunspell's pipe-mode output: `*`, `+` and `-` accept the
    /// word, `&` refuses it with suggestions, `#` refuses it without any.
    pub(super) fn parse_cli_answer(
        stdout: &str,
        want_suggestions: bool,
    ) -> Option<(bool, Vec<String>)> {
        for line in stdout.lines() {
            if line.starts_with('*') || line.starts_with('+') || line.starts_with('-') {
                return Some((true, Vec::new()));
            }
            if line.starts_with('#') {
                return Some((false, Vec::new()));
            }
            if line.starts_with('&') {
                let mut suggs = Vec::new();
                if want_suggestions {
                    if let Some(pos) = line.find(':') {
                        for s in line[pos + 1..].split(',') {
                            let item = s.trim();
                            if !item.is_empty() && suggs.len() < 5 {
                                suggs.push(item.to_string());
                            }
                        }
                    }
                }
                return Some((false, suggs));
            }
        }
        None
    }
}

// ============================================================================
// Fallback Backend
// ============================================================================
mod fallback_impl {
    pub struct FallbackSpeller;
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use super::SystemSpeller;
    use std::cell::RefCell;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    thread_local! {
        static HELD: RefCell<Option<SystemSpeller>> = const { RefCell::new(None) };
    }

    // The editor keeps its speller in a thread-local, so the checker is
    // released as its thread exits. The speller lives in the process-wide
    // MTA, so thread exit must not unload the spell-checker DLL out from
    // under the next thread that uses it.
    #[test]
    fn speller_survives_com_unload_reload_cycles() {
        const ROUNDS: usize = 64;
        // The speller follows the Windows language, so a real word is right
        // on one machine and wrong on another. This one is in no language.
        const NOT_A_WORD: &str = "qzxvkjwq";
        let completed = Arc::new(AtomicUsize::new(0));
        for _ in 0..ROUNDS {
            let completed = Arc::clone(&completed);
            let handle = std::thread::spawn(move || {
                HELD.with(|cell| {
                    let mut cell = cell.borrow_mut();
                    *cell = Some(SystemSpeller::new(None));
                    let speller = cell.as_ref().expect("speller just made");
                    // Only a checker that answered can flag a word: a failed
                    // call, like no checker at all, takes any word as right.
                    let (ok, _) = speller.check_word(NOT_A_WORD, false);
                    assert_eq!(
                        ok,
                        !speller.is_available(),
                        "{NOT_A_WORD:?} judged by the {} speller",
                        speller.language()
                    );
                    // Release the interface while its COM apartment is still
                    // initialized; TLS destructors run after Windows tears
                    // down the thread's COM state.
                    *cell = None;
                });
                completed.fetch_add(1, Ordering::Relaxed);
            });
            handle.join().expect("speller thread panicked");
        }
        assert_eq!(completed.load(Ordering::Relaxed), ROUNDS);
    }
}

#[cfg(test)]
mod sanitize_tests {
    use super::{sanitize_hunspell_lang, sanitize_hunspell_word};

    #[test]
    fn hunspell_lang_allows_bcp47_and_blocks_traversal_and_flags() {
        assert_eq!(sanitize_hunspell_lang("en-US").as_deref(), Some("en_US"));
        assert_eq!(sanitize_hunspell_lang("tr_TR").as_deref(), Some("tr_TR"));
        assert_eq!(sanitize_hunspell_lang("C").as_deref(), Some("C"));

        assert_eq!(sanitize_hunspell_lang(""), None);
        assert_eq!(sanitize_hunspell_lang("-d"), None);
        assert_eq!(sanitize_hunspell_lang("--version"), None);
        assert_eq!(sanitize_hunspell_lang("../../etc/passwd"), None);
        assert_eq!(sanitize_hunspell_lang("en US"), None);
        assert_eq!(sanitize_hunspell_lang("en\0US"), None);
        assert_eq!(sanitize_hunspell_lang("en\nUS"), None);
        assert_eq!(sanitize_hunspell_lang(&"a".repeat(33)), None);
        let max_valid = "a".repeat(32);
        assert_eq!(sanitize_hunspell_lang(&max_valid), Some(max_valid));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_misspelled_word_without_suggestions_is_still_misspelled() {
        use super::linux_impl::parse_cli_answer;
        const BANNER: &str =
            "@(#) International Ispell Version 3.2.06 (but really Hunspell 1.7.2)\n";
        let answer = |line: &str| parse_cli_answer(&format!("{BANNER}{line}\n\n"), true);
        assert_eq!(answer("*"), Some((true, vec![])));
        assert_eq!(
            answer("& helo 2 1: hello, help"),
            Some((false, vec!["hello".into(), "help".into()]))
        );
        assert_eq!(answer("# xqzzvw 1"), Some((false, vec![])));
        // Nothing but the banner is no verdict.
        assert_eq!(parse_cli_answer(BANNER, true), None);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_language_without_a_dictionary_is_not_available() {
        // No system has a dictionary for this tag, so nothing can judge a
        // word unless a plain wordlist (/usr/share/dict/words) is installed.
        let speller = super::SystemSpeller::new(Some("qx-QX"));
        let wordlist = std::path::Path::new("/usr/share/dict/words").is_file();
        assert_eq!(speller.is_available(), wordlist);
    }

    #[test]
    fn hunspell_word_strips_newlines_and_control_bytes() {
        assert_eq!(sanitize_hunspell_word("house").as_deref(), Some("house"));
        assert_eq!(
            sanitize_hunspell_word("foo\n*inject\r\0").as_deref(),
            Some("foo*inject")
        );
        assert_eq!(sanitize_hunspell_word("\r\n\0 "), None);
        assert_eq!(sanitize_hunspell_word(""), None);
    }
}
