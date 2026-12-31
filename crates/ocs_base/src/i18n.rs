//! Application language selection and embedded Fluent resources.

use i18n_embed::fluent::{fluent_language_loader, FluentLanguageLoader};
#[cfg(all(not(target_arch = "wasm32"), not(any(test, feature = "test-isolation"))))]
use i18n_embed::DesktopLanguageRequester;
use i18n_embed::LanguageLoader;
#[cfg(target_arch = "wasm32")]
use i18n_embed::WebLanguageRequester;
use rust_embed::RustEmbed;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::Mutex;
use std::sync::OnceLock;

#[path = "locale_catalog.rs"]
mod locale_catalog;

#[derive(RustEmbed)]
#[folder = "../../locales/"]
struct Localizations;

/// Folders whose `<tag>/<file>` is read instead of the embedded copy, so a
/// translation can be tried or fixed without a new build (#5171): the
/// `locales` folder in the user's config folder, then the one next to the
/// executable.
#[cfg(not(target_arch = "wasm32"))]
fn override_dirs() -> &'static [std::path::PathBuf] {
    static DIRS: OnceLock<Vec<std::path::PathBuf>> = OnceLock::new();
    DIRS.get_or_init(|| {
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(std::path::Path::to_path_buf));
        crate::config::config_dir()
            .into_iter()
            .chain(exe_dir)
            .map(|dir| dir.join("locales"))
            .collect()
    })
}

/// A locale file (`de-DE/opencadstudio.ftl`): the first override folder that
/// has it, else the embedded one.
fn locale_file(path: &str) -> Option<Cow<'static, [u8]>> {
    #[cfg(not(target_arch = "wasm32"))]
    for dir in override_dirs() {
        if let Ok(data) = std::fs::read(dir.join(path)) {
            return Some(Cow::Owned(data));
        }
    }
    Localizations::get(path).map(|file| file.data)
}

/// The catalogs as the loader sees them: [`locale_file`] for each file, the
/// embedded set for which languages exist.
struct Locales;

impl i18n_embed::I18nAssets for Locales {
    fn get_files(&self, file_path: &str) -> Vec<Cow<'_, [u8]>> {
        locale_file(file_path).into_iter().collect()
    }

    fn filenames_iter(&self) -> Box<dyn Iterator<Item = String> + '_> {
        Box::new(Localizations::iter().map(|name| name.to_string()))
    }
}

/// User-selectable UI language. `System` keeps following the platform's
/// preferred locale while explicit choices remain stable across restarts.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq, Serialize, Deserialize)]
pub enum Language {
    #[default]
    #[serde(rename = "system")]
    System,
    #[serde(rename = "en-US")]
    EnUs,
    #[serde(rename = "bg-BG")]
    BgBg,
    #[serde(rename = "tr-TR")]
    TrTr,
    #[serde(rename = "nl-NL")]
    NlNl,
    #[serde(rename = "fr-FR")]
    FrFr,
    #[serde(rename = "de-DE")]
    DeDe,
    #[serde(rename = "hi-IN")]
    HiIn,
    #[serde(rename = "ru-RU")]
    RuRu,
    #[serde(rename = "zh-CN")]
    ZhCn,
    #[serde(rename = "es-ES")]
    EsEs,
    #[serde(rename = "pt-BR")]
    PtBr,
    #[serde(rename = "ar-SA")]
    ArSa,
    #[serde(rename = "ja-JP")]
    JaJp,
    #[serde(rename = "ko-KR")]
    KoKr,
    #[serde(rename = "lo-LA")]
    LoLa,
    #[serde(rename = "cs-CZ")]
    CsCz,
    #[serde(rename = "it-IT")]
    ItIt,
    #[serde(rename = "fi-FI")]
    FiFi,
    #[serde(rename = "hu-HU")]
    HuHu,
    #[serde(rename = "pl-PL")]
    PlPl,
    #[serde(rename = "zh-TW")]
    ZhTw,
    #[serde(rename = "el-GR")]
    ElGr,
    #[serde(rename = "vi-VN")]
    ViVn,
    #[serde(rename = "uz-UZ")]
    UzUz,
}

impl Language {
    pub const ALL: [Language; 25] = [
        Language::System,
        Language::EnUs,
        Language::BgBg,
        Language::PtBr,
        Language::CsCz,
        Language::NlNl,
        Language::FrFr,
        Language::FiFi,
        Language::DeDe,
        Language::ElGr,
        Language::HuHu,
        Language::ItIt,
        Language::JaJp,
        Language::KoKr,
        Language::LoLa,
        Language::PlPl,
        Language::RuRu,
        Language::ZhCn,
        Language::EsEs,
        Language::ZhTw,
        Language::TrTr,
        Language::HiIn,
        Language::ArSa,
        Language::ViVn,
        Language::UzUz,
    ];

    fn requested(self) -> Vec<i18n_embed::unic_langid::LanguageIdentifier> {
        match self {
            Language::System => system_languages(),
            Language::EnUs => vec!["en-US".parse().expect("valid locale")],
            Language::BgBg => vec!["bg-BG".parse().expect("valid locale")],
            Language::TrTr => vec!["tr-TR".parse().expect("valid locale")],
            Language::NlNl => vec!["nl-NL".parse().expect("valid locale")],
            Language::FrFr => vec!["fr-FR".parse().expect("valid locale")],
            Language::DeDe => vec!["de-DE".parse().expect("valid locale")],
            Language::HiIn => vec!["hi-IN".parse().expect("valid locale")],
            Language::RuRu => vec!["ru-RU".parse().expect("valid locale")],
            Language::ZhCn => vec!["zh-CN".parse().expect("valid locale")],
            Language::EsEs => vec!["es-ES".parse().expect("valid locale")],
            Language::PtBr => vec!["pt-BR".parse().expect("valid locale")],
            Language::ArSa => vec!["ar-SA".parse().expect("valid locale")],
            Language::JaJp => vec!["ja-JP".parse().expect("valid locale")],
            Language::KoKr => vec!["ko-KR".parse().expect("valid locale")],
            Language::LoLa => vec!["lo-LA".parse().expect("valid locale")],
            Language::CsCz => vec!["cs-CZ".parse().expect("valid locale")],
            Language::ItIt => vec!["it-IT".parse().expect("valid locale")],
            Language::FiFi => vec!["fi-FI".parse().expect("valid locale")],
            Language::HuHu => vec!["hu-HU".parse().expect("valid locale")],
            Language::PlPl => vec!["pl-PL".parse().expect("valid locale")],
            Language::ZhTw => vec!["zh-TW".parse().expect("valid locale")],
            Language::ElGr => vec!["el-GR".parse().expect("valid locale")],
            Language::ViVn => vec!["vi-VN".parse().expect("valid locale")],
            Language::UzUz => vec!["uz-UZ".parse().expect("valid locale")],
        }
    }

    /// The picker label: the name in the interface language, then the locale
    /// code, so a closed list's type-ahead finds any language with plain
    /// letters even where the names need an input method to type.
    pub fn label(self) -> String {
        let name = match self {
            Language::System => return crate::tr!("language", "system"),
            Language::EnUs => crate::tr!("language", "english"),
            Language::BgBg => crate::tr!("language", "bulgarian"),
            Language::TrTr => crate::tr!("language", "turkish"),
            Language::NlNl => crate::tr!("language", "dutch"),
            Language::FrFr => crate::tr!("language", "french"),
            Language::DeDe => crate::tr!("language", "german"),
            Language::HiIn => crate::tr!("language", "hindi"),
            Language::RuRu => crate::tr!("language", "russian"),
            Language::ZhCn => crate::tr!("language", "chinese-simplified"),
            Language::EsEs => crate::tr!("language", "spanish"),
            Language::PtBr => crate::tr!("language", "portuguese"),
            Language::ArSa => crate::tr!("language", "arabic"),
            Language::JaJp => crate::tr!("language", "japanese"),
            Language::KoKr => crate::tr!("language", "korean"),
            Language::LoLa => crate::tr!("language", "lao"),
            Language::CsCz => crate::tr!("language", "czech"),
            Language::ItIt => crate::tr!("language", "italian"),
            Language::FiFi => crate::tr!("language", "finnish"),
            Language::HuHu => crate::tr!("language", "hungarian"),
            Language::PlPl => crate::tr!("language", "polish"),
            Language::ZhTw => crate::tr!("language", "chinese-traditional"),
            Language::ElGr => crate::tr!("language", "greek"),
            Language::ViVn => crate::tr!("language", "vietnamese"),
            Language::UzUz => crate::tr!("language", "uzbek"),
        };
        format!("{name} ({})", self.requested()[0])
    }
}

impl std::fmt::Display for Language {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let label = self.label();
        f.write_str(&label)
    }
}

fn system_languages() -> Vec<i18n_embed::unic_langid::LanguageIdentifier> {
    // The unit tests compare English prompts and messages through one
    // process-wide loader, and every `apply_config` of a default config asks
    // for the system language, so the machine's locale must never reach
    // them — not even from a test that runs in parallel.
    #[cfg(any(test, feature = "test-isolation"))]
    {
        vec!["en-US"
            .parse()
            .expect("en-US is a valid language identifier")]
    }

    #[cfg(not(any(test, feature = "test-isolation")))]
    {
        #[cfg(target_arch = "wasm32")]
        let mut requested = WebLanguageRequester::requested_languages();
        #[cfg(not(target_arch = "wasm32"))]
        let requested = DesktopLanguageRequester::requested_languages();

        // `navigator.languages` may be empty in privacy-restricted browser
        // contexts. The singular preference is still exposed by mainstream
        // browsers, so keep it as the first fallback before English.
        #[cfg(target_arch = "wasm32")]
        if requested.is_empty() {
            if let Some(language) = web_sys::window()
                .and_then(|window| window.navigator().language())
                .and_then(|language| language.parse().ok())
            {
                requested.push(language);
            }
        }

        requested
    }
}

fn load_language(
    loader: &FluentLanguageLoader,
    language: Language,
) -> Result<(), i18n_embed::I18nEmbedError> {
    let mut requested = language.requested();
    if requested.is_empty() {
        requested.push(loader.fallback_language().clone());
    }
    #[allow(unused_variables)]
    let selected = i18n_embed::select(loader, &Locales, &requested)?;
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(language) = selected.first() {
        ocs_plugin_api::process::set_host_language(&language.to_string());
    }
    #[cfg(target_arch = "wasm32")]
    if let Some(language) = selected.first() {
        if let Some(root) = web_sys::window()
            .and_then(|window| window.document())
            .and_then(|document| document.document_element())
        {
            let _ = root.set_attribute("lang", &language.to_string());
            let direction = if language.to_string().starts_with("ar") {
                "rtl"
            } else {
                "ltr"
            };
            let _ = root.set_attribute("dir", direction);
        }
    }
    Ok(())
}

/// `text` without the Unicode isolation marks Fluent puts around each
/// placeable: what a translated message gives a name (a style named "Copy of
/// X") must hold only the characters it shows.
pub fn plain(text: String) -> String {
    if text.contains(['\u{2068}', '\u{2069}']) {
        text.replace(['\u{2068}', '\u{2069}'], "")
    } else {
        text
    }
}

pub fn loader() -> &'static FluentLanguageLoader {
    static LOADER: OnceLock<FluentLanguageLoader> = OnceLock::new();
    LOADER.get_or_init(|| {
        let loader = fluent_language_loader!();
        if let Err(error) = load_language(&loader, Language::System) {
            eprintln!("Unable to load system UI language: {error}");
            loader
                .load_languages(&Locales, &[loader.fallback_language().clone()])
                .expect("fallback UI language must be embedded");
        }
        loader
    })
}

static ACTIVE_LANGUAGE: AtomicU8 = AtomicU8::new(0);
static LANGUAGE_READY: AtomicBool = AtomicBool::new(false);
static LANGUAGE_SWITCH_LOCK: Mutex<()> = Mutex::new(());

fn language_to_index(language: Language) -> u8 {
    Language::ALL
        .iter()
        .position(|candidate| *candidate == language)
        .unwrap_or(0) as u8
}

pub fn active_language() -> Language {
    let idx = ACTIVE_LANGUAGE.load(Ordering::Acquire) as usize;
    Language::ALL.get(idx).copied().unwrap_or(Language::System)
}

/// Apply a user preference process-wide. The loader swaps resources atomically,
/// so the next Iced view pass immediately receives the new language.
pub fn set_language(language: Language) -> Result<(), i18n_embed::I18nEmbedError> {
    let _guard = LANGUAGE_SWITCH_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if LANGUAGE_READY.load(Ordering::Acquire) && language == active_language() {
        return Ok(());
    }
    let result = switch_language(loader(), language);
    // Even a failed switch may leave the loader partly on the new language;
    // the memo is keyed by it, so key it by what was asked for.
    ACTIVE_LANGUAGE.store(language_to_index(language), Ordering::Release);
    LANGUAGE_READY.store(result.is_ok(), Ordering::Release);
    result
}

fn switch_language(
    loader: &FluentLanguageLoader,
    language: Language,
) -> Result<(), i18n_embed::I18nEmbedError> {
    let result = load_language(loader, language);
    LANGUAGE_GENERATION.fetch_add(1, Ordering::Release);
    result
}

/// The tag of the language the catalog shows, as `de-DE`.
pub fn active_language_tag() -> String {
    loader()
        .current_languages()
        .into_iter()
        .next()
        .unwrap_or_else(|| loader().fallback_language().clone())
        .to_string()
}

/// Catalog ids of a source string, memoized per thread. The catalog is one
/// string `match` over thousands of arms, a linear scan per call; labels are
/// looked up on every view pass and per selected object in the Properties
/// panel, so the scan dominated those paths (#1999).
fn catalog_ids(source: &str) -> Option<(&'static str, &'static str)> {
    type Ids = rustc_hash::FxHashMap<Box<str>, Option<(&'static str, &'static str)>>;
    thread_local! {
        static IDS: std::cell::RefCell<Ids> = std::cell::RefCell::default();
    }
    IDS.with(|ids| {
        if let Some(found) = ids.borrow().get(source) {
            return *found;
        }
        let found = locale_catalog::message_attribute(source);
        let mut ids = ids.borrow_mut();
        // Runtime text (names, values) can reach `t!` too; stay bounded.
        if ids.len() >= 16_384 {
            ids.clear();
        }
        ids.insert(source.into(), found);
        found
    })
}

/// Whether the catalogs have a key for the English text `source`, so that a
/// language can translate it.
pub fn in_catalog(source: &str) -> bool {
    catalog_ids(source).is_some()
}

/// Translate an application-facing source label from the complete UI catalog.
///
/// Stable semantic ids remain preferable for new code. This compatibility
/// layer lets existing UI surfaces move to Fluent without turning command
/// tokens, property ids, file-format values, or plug-in supplied text into
/// translatable data.
pub fn translate(source: impl AsRef<str>) -> Cow<'static, str> {
    let source = source.as_ref();
    match catalog_ids(source) {
        Some((message_id, attribute_id)) => {
            Cow::Borrowed(cached_translation(source, message_id, attribute_id))
        }
        None => Cow::Owned(source.to_string()),
    }
}

pub fn format_attribute(
    message: &str,
    attribute: &str,
    arguments: &[(&str, &str)],
) -> Option<String> {
    format_attribute_with(loader(), message, attribute, arguments)
}

fn format_attribute_with(
    loader: &FluentLanguageLoader,
    message: &str,
    attribute: &str,
    arguments: &[(&str, &str)],
) -> Option<String> {
    let arguments = arguments.iter().copied().collect();
    loader
        .with_fluent_message_and_bundle(message, |message, bundle| {
            let pattern = message.get_attribute(attribute)?;
            let mut errors = Vec::new();
            let rendered = bundle.format_pattern(pattern.value(), Some(&arguments), &mut errors);
            errors.is_empty().then(|| rendered.into_owned())
        })
        .flatten()
}

/// `String::replace` of `marker` when present; `str::replace` copies the
/// whole string even when the marker is absent, which is the common case
/// (Fluent patterns carry only the `__ocs_arg_` form).
fn replace_if_present(text: &mut String, marker: &str, value: &str) {
    if text.contains(marker) {
        *text = text.replace(marker, value);
    }
}

/// Translate a catalog message and replace the named values used by legacy
/// command prompts. Markers preserve values through Fluent parsing.
pub fn translate_args(source: impl AsRef<str>, args: &[(&str, String)]) -> Cow<'static, str> {
    let source = source.as_ref();
    let mut translated = catalog_ids(source)
        .map(|(message_id, attribute_id)| {
            cached_translation(source, message_id, attribute_id).to_string()
        })
        .unwrap_or_else(|| source.to_string());
    for (name, value) in args {
        replace_if_present(&mut translated, &format!("__ocs_arg_{name}__"), value);
        replace_if_present(&mut translated, &format!("%{{{name}}}"), value);
    }
    Cow::Owned(translated)
}

/// Translate a Rust formatting template after its values have been rendered.
/// The catalog stores positional markers, while this function recovers each
/// rendered value from the English template and places it in the localized
/// sentence. File names, handles, counts, and command values therefore remain
/// data instead of being sent through translation.
pub fn translate_format(template: &str, rendered: String) -> Cow<'static, str> {
    let Some((message_id, attribute_id)) = catalog_ids(template) else {
        return Cow::Owned(rendered);
    };
    let Some(values) = format_values(template, &rendered) else {
        return Cow::Owned(rendered);
    };
    let mut translated = cached_translation(template, message_id, attribute_id).to_string();
    for (index, value) in values.iter().enumerate() {
        replace_if_present(&mut translated, &format!("__ocs_fmt_{index}__"), value);
    }
    Cow::Owned(translated)
}

/// Bumped whenever `set_language` swaps the loaded Fluent resources, so the
/// per-thread label memo below re-renders instead of serving the old language.
static LANGUAGE_GENERATION: AtomicU64 = AtomicU64::new(0);

/// Changes whenever the language does, for caches of translated text.
pub fn language_generation() -> u64 {
    LANGUAGE_GENERATION.load(Ordering::Acquire)
}

/// A label that is already rendered is the same string every time, so the
/// translated text is memoized per thread on top of the id memo. A view pass
/// translates hundreds of labels and the Properties panel translates dozens
/// per selected object; without this each hit still walked the Fluent bundles
/// and allocated a fresh `String`.
type LanguageLabelMap =
    rustc_hash::FxHashMap<Language, rustc_hash::FxHashMap<Box<str>, &'static str>>;

fn cached_translation(
    source: &str,
    message_id: &str,
    attribute_id: &str,
) -> &'static str {
    thread_local! {
        static LABELS: RefCell<LanguageLabelMap> = RefCell::default();
    }
    LABELS.with(|labels| {
        cached_translation_with(
            loader(),
            labels,
            active_language(),
            LANGUAGE_GENERATION.load(Ordering::Acquire),
            source,
            message_id,
            attribute_id,
        )
    })
}

/// Fluent drops the spaces around a value, so the indent of a list line
/// ("  Alignment:") is lost in every catalog. Put back what `source` has.
fn with_spacing_of(source: &str, label: String) -> String {
    let text = label.trim_matches(' ');
    let body = source.trim_matches(' ');
    if text.is_empty() || body.is_empty() || body.len() == source.len() {
        return label;
    }
    let lead = &source[..source.len() - source.trim_start_matches(' ').len()];
    let trail = &source[source.trim_end_matches(' ').len()..];
    format!("{lead}{text}{trail}")
}

fn cached_translation_with(
    loader: &FluentLanguageLoader,
    labels: &RefCell<LanguageLabelMap>,
    language: Language,
    generation: u64,
    source: &str,
    message_id: &str,
    attribute_id: &str,
) -> &'static str {
    if let Some(&label) = labels.borrow().get(&language).and_then(|map| map.get(source)) {
        if source.contains('[') {
            let needs_refresh = OPTION_GROUPS.with(|cell| cell.borrow().0 != generation);
            if needs_refresh {
                record_option_groups_with_gen(generation, source, label);
            }
        }
        return label;
    }
    let label = with_spacing_of(source, loader.get_attr(message_id, attribute_id));
    let label: &'static str = Box::leak(label.into_boxed_str());
    labels
        .borrow_mut()
        .entry(language)
        .or_default()
        .insert(source.into(), label);
    record_option_groups_with_gen(generation, source, label);
    label
}

thread_local! {
    /// Translated `[A/B/C]` option list → the source list paired with the
    /// `LANGUAGE_GENERATION` that populated it, so language switches discard
    /// stale option mappings cleanly.
    static OPTION_GROUPS: RefCell<(u64, rustc_hash::FxHashMap<String, String>)> =
        RefCell::new((0, rustc_hash::FxHashMap::default()));
}

/// The `[...]` option lists of a prompt, Fluent isolation marks removed.
fn option_groups(text: &str) -> Vec<String> {
    plain(text.to_string())
        .split('[')
        .skip(1)
        .filter_map(|rest| rest.split_once(']').map(|(group, _)| group.to_string()))
        .collect()
}

fn record_option_groups_with_gen(generation: u64, source: &str, translated: &str) {
    if !source.contains('[') {
        return;
    }
    let (source, translated) = (option_groups(source), option_groups(translated));
    if source.len() != translated.len() {
        return;
    }
    OPTION_GROUPS.with(|cell| {
        let mut guard = cell.borrow_mut();
        if guard.0 != generation {
            guard.0 = generation;
            guard.1.clear();
        }
        if guard.1.len() >= 16_384 {
            guard.1.clear();
        }
        for (source, translated) in source.into_iter().zip(translated) {
            if source != translated && source.split('/').count() == translated.split('/').count()
            {
                guard.1.insert(translated, source);
            }
        }
    });
}

/// The source option a typed answer picks from a translated prompt's `[...]`
/// list: the whole localized option, or a prefix only one option has. Commands
/// compare against source keywords, so `M` for `Monde` must reach UCS as
/// `World`. `_`-prefixed input is the source keyword already; `None` when
/// nothing localized matches.
pub fn source_option(prompt: &str, typed: &str) -> Option<String> {
    source_option_at_gen(LANGUAGE_GENERATION.load(Ordering::Acquire), prompt, typed)
}

fn source_option_at_gen(generation: u64, prompt: &str, typed: &str) -> Option<String> {
    let typed = typed.trim().to_lowercase();
    if typed.is_empty() || typed.starts_with('_') {
        return None;
    }
    OPTION_GROUPS.with(|cell| {
        let mut guard = cell.borrow_mut();
        if guard.0 != generation {
            guard.0 = generation;
            guard.1.clear();
        }
        let map = &guard.1;
        let mut prefixed = Vec::new();
        for group in option_groups(prompt) {
            let Some(source) = map.get(&group) else {
                continue;
            };
            for (local, option) in group.split('/').zip(source.split('/')) {
                let local = local.trim().to_lowercase();
                if local == typed {
                    return Some(option.trim().to_string());
                }
                // A typed number is a value, never an abbreviation: `1`
                // must not pick a `1-255` range option (#4713).
                if local.starts_with(&typed) && typed.parse::<f64>().is_err() {
                    prefixed.push(option.trim());
                }
            }
        }
        match prefixed.as_slice() {
            [option] => Some(option.to_string()),
            _ => None,
        }
    })
}

fn format_values(template: &str, rendered: &str) -> Option<Vec<String>> {
    let mut literals = vec![String::new()];
    let mut chars = template.chars().peekable();
    while let Some(ch) = chars.next() {
        match (ch, chars.peek().copied()) {
            ('{', Some('{')) => {
                chars.next();
                literals.last_mut()?.push('{');
            }
            ('}', Some('}')) => {
                chars.next();
                literals.last_mut()?.push('}');
            }
            ('{', _) => {
                let mut closed = false;
                for inner in chars.by_ref() {
                    if inner == '}' {
                        closed = true;
                        break;
                    }
                }
                if !closed {
                    return None;
                }
                literals.push(String::new());
            }
            ('}', _) => return None,
            _ => literals.last_mut()?.push(ch),
        }
    }

    let mut cursor = 0;
    if !rendered.starts_with(&literals[0]) {
        return None;
    }
    cursor += literals[0].len();
    let mut values = Vec::with_capacity(literals.len().saturating_sub(1));
    for index in 1..literals.len() {
        let separator = &literals[index];
        if index + 1 == literals.len() {
            // The text after the last value ends the line: a value that
            // holds it (a distance "100.000m" before a closing ".") is not
            // cut at its first occurrence.
            let end = rendered.len().checked_sub(separator.len()).filter(|end| *end >= cursor && rendered.ends_with(separator.as_str()))?;
            values.push(rendered[cursor..end].to_string());
            cursor = rendered.len();
        } else {
            let offset = rendered[cursor..].find(separator)?;
            values.push(rendered[cursor..cursor + offset].to_string());
            cursor += offset + separator.len();
        }
    }
    (cursor == rendered.len()).then_some(values)
}

/// Built-in ribbon modules have stable ids; plug-ins keep their supplied title
/// until they provide their own localization bundle.
pub fn ribbon_module_title(id: &str, fallback: &str) -> String {
    match id {
        "draw" | "home3d" | "home3d_basics" | "home_civil" => crate::tr!("ribbon-tab", "home"),
        "parametric" => crate::tr!("ribbon-tab", "parametric"),
        "annotate" | "annotate_civil" => crate::tr!("ribbon-tab", "annotate"),
        "insert" | "insert_civil" => crate::tr!("ribbon-tab", "insert"),
        "model" => crate::tr!("ribbon-tab", "solid"),
        "surface" => crate::tr!("ribbon-tab", "surface"),
        "mesh" => crate::tr!("ribbon-tab", "mesh"),
        "civil" => crate::tr!("ribbon-tab", "civil"),
        "modify_civil" => crate::tr!("ribbon-tab", "modify"),
        "analyze_civil" => crate::tr!("ribbon-tab", "analyze"),
        "layout" => crate::tr!("ribbon-tab", "layout"),
        "manage" => crate::tr!("ribbon-tab", "manage"),
        "output" | "output_civil" => crate::tr!("ribbon-tab", "output"),
        "view" => crate::tr!("ribbon-tab", "view"),
        "block_editor" => crate::tr!("ribbon-tab", "block-editor"),
        "user" => crate::tr!("ribbon-tab", "user"),
        // A tab the user made keeps the name they typed.
        _ if id.starts_with("user:") => fallback.to_string(),
        _ => translate(fallback).into_owned(),
    }
}

/// Looks up a Fluent message (and optional attribute) at run time. The ids
/// are checked against the en-US catalog by `tr_ids_exist_in_catalog`, not
/// by a proc macro: `i18n_embed_fl::fl!` re-parsed the whole catalog on
/// every call and dominated the compile time of every crate using it.
#[macro_export]
macro_rules! tr {
    ($message_id:literal, $attribute_id:literal $(,)?) => {
        $crate::i18n::loader().get_attr($message_id, $attribute_id)
    };
    ($message_id:literal, $attribute_id:literal, $($name:ident = $value:expr),+ $(,)?) => {
        $crate::i18n::loader().get_attr_args_concrete($message_id, $attribute_id, {
            let mut args = ::std::collections::HashMap::new();
            $(args.insert(stringify!($name), $value.into());)+
            args
        })
    };
    ($message_id:literal $(,)?) => {
        $crate::i18n::loader().get($message_id)
    };
    ($message_id:literal, $($name:ident = $value:expr),+ $(,)?) => {
        $crate::i18n::loader().get_args_concrete($message_id, {
            let mut args = ::std::collections::HashMap::new();
            $(args.insert(stringify!($name), $value.into());)+
            args
        })
    };
}

/// Source-catalog compatibility macro used while the existing interface is
/// migrated to semantic Fluent ids. Named arguments mirror the command prompt
/// placeholders already present in the source catalog.
#[macro_export]
macro_rules! t {
    ($source:expr $(,)?) => {
        $crate::i18n::translate($source)
    };
    ($source:expr, $($name:ident = $value:expr),+ $(,)?) => {
        $crate::i18n::translate_args(
            $source,
            &[$((stringify!($name), ($value).to_string())),+],
        )
    };
}

/// Localized counterpart of `format!` for application-facing messages.
#[macro_export]
macro_rules! tf {
    ($template:literal $($args:tt)*) => {{
        let rendered = format!($template $($args)*);
        $crate::i18n::translate_format($template, rendered)
    }};
}

/// A command's or system variable's one-line summary in the interface
/// language, from `locales/<tag>/command-summaries.txt` (`NAME = summary`
/// lines). `None` where the language has no such file or line, so the
/// English summary of the help page stays (#3191).
pub fn command_summary(name: &str) -> Option<&'static str> {
    type Table = rustc_hash::FxHashMap<Box<str>, &'static str>;
    static TABLES: OnceLock<Mutex<rustc_hash::FxHashMap<String, &'static Table>>> =
        OnceLock::new();
    let tag = active_language_tag();
    let table = *TABLES
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .entry(tag.clone())
        .or_insert_with(|| {
            let mut table = Table::default();
            if let Some(file) = locale_file(&format!("{tag}/command-summaries.txt")) {
                let text: &'static str =
                    Box::leak(String::from_utf8_lossy(&file).into_owned().into_boxed_str());
                for line in text.lines().filter(|line| !line.starts_with('#')) {
                    if let Some((key, summary)) = line.split_once(" = ") {
                        table.insert(key.trim().into(), summary.trim());
                    }
                }
            }
            Box::leak(Box::new(table))
        });
    table.get(name).copied()
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;
    use std::collections::BTreeSet;

    /// Every tab in the ribbon's list of tabs has a name in the catalog, the
    /// contextual ones and the LISP plugin's too (#6226, #6227).
    #[test]
    fn contextual_and_plugin_ribbon_names_are_in_the_catalog() {
        for title in [
            "Table Cell",
            "Text Editor",
            "Hatch",
            "Image",
            "OpenCAD LISP",
            "OpenCAD LISP Scripting",
            "OpenCAD LISP IDE",
            "Appload",
            "Scripts",
            "Reload",
            "Folder",
        ] {
            let (message, attribute) = catalog_ids(title).expect(title);
            let loader = FluentLanguageLoader::new("opencadstudio", "en-US".parse().unwrap());
            load_language(&loader, Language::ZhTw).unwrap();
            let text = loader.get_attr(message, attribute);
            assert!(!text.is_empty(), "{title}");
            let name = title.starts_with("OpenCAD LISP") && title != "OpenCAD LISP Scripting";
            assert_eq!(text == title, name, "{title}: {text}");
            assert_eq!(ribbon_module_title("other", title), translate(title));
            assert_eq!(ribbon_module_title("user:mine", title), title);
        }
    }

    // Tool names are also command tokens. Only the displayed text is localized (#6234).
    #[test]
    fn block_editor_ribbon_and_authoring_palettes_are_localized() {
        let english = FluentLanguageLoader::new("opencadstudio", "en-US".parse().unwrap());
        load_language(&english, Language::EnUs).unwrap();
        let palette = "authoring-palettes";
        let attributes = english
            .with_fluent_message_and_bundle(palette, |message, _| {
                message
                    .attributes()
                    .map(|attribute| attribute.id().to_owned())
                    .collect::<Vec<_>>()
            })
            .unwrap();

        for language in [Language::ZhTw, Language::ZhCn, Language::PlPl] {
            let loader = FluentLanguageLoader::new("opencadstudio", "en-US".parse().unwrap());
            load_language(&loader, language).unwrap();
            let check = |title: &str| {
                let (message, attribute) = catalog_ids(title).expect(title);
                let label = loader.get_attr(message, attribute);
                assert!(!label.trim().is_empty(), "{title} in {language:?}");
                assert_ne!(label, title, "{title} in {language:?}");
                // A composed set name can contain a single untranslated parameter.
                assert!(
                    !label.contains("Polar") && !label.contains("Visibility"),
                    "{title} in {language:?}: {label}"
                );
                label
            };
            assert_ne!(check("Vertical"), check("Perpendicular"), "{language:?}");
            for title in [
                "Block Editor",
                "Construction Geometry",
                "Action Parameters",
                "Authoring Palettes",
                "Parameters",
                "Constraints",
                "Geometric Constraints",
                "Constraint Parameters",
                "Polar",
                "Visibility",
                "Move",
                "Polar Array",
            ] {
                check(title);
            }
            for attribute in &attributes {
                check(&english.get_attr(palette, attribute));
            }
        }
    }

    #[test]
    fn traditional_chinese_block_editor_uses_the_same_terms_across_controls() {
        let loader = FluentLanguageLoader::new("opencadstudio", "en-US".parse().unwrap());
        load_language(&loader, Language::ZhTw).unwrap();
        let label = |source: &str| {
            let (group, key) = catalog_ids(source).expect(source);
            loader.get_attr(group, key)
        };
        let visibility = loader.get_attr("bparameter-type", "visibility");
        assert_eq!(visibility, "可見性");
        assert_eq!(label("Visibility"), visibility);
        assert_eq!(label("Visibility States"), label("Visibility state"));
        assert_eq!(label("Visibility Mode"), format!("{visibility}模式"));
        for (term, key) in [
            ("可見性", "visibility-set"),
            ("可見性", "visibility-tip"),
            ("可見性", "this-block-already-has-a-visibility-parameter"),
            ("查閱", "lookup-set"),
            ("查閱", "lookup-tip"),
            ("查閱", "lookup-action-tip"),
            ("查閱", "lookup-action-bar"),
        ] {
            let text = loader.get_attr("authoring-palettes", key);
            assert!(text.contains(term), "{key}: {text}");
        }
        assert_eq!(label("Lookup"), "查閱");
        assert_eq!(label("Lookup Table"), "查閱表");
        assert_eq!(label("Lookup table"), label("Lookup Table"));
        for source in [
            "Constraints",
            "Geometric Constraints",
            "Constraint Parameters",
            "Delete Constraints",
        ] {
            assert!(label(source).contains("拘束"), "{source}");
        }
    }

    #[test]
    fn block_editor_property_labels_and_choices_are_localized() {
        for language in [Language::PlPl, Language::ZhCn, Language::ZhTw] {
            let loader = FluentLanguageLoader::new("opencadstudio", "en-US".parse().unwrap());
            load_language(&loader, language).unwrap();
            // These captions also arrive through dynamic lookups from the model.
            for source in [
                "Add parameter",
                "name",
                "formula",
                "Varies",
                "Block Reference",
                "Block Unit",
                "Unit factor",
                "Enable Annotative to match orientation to layout.",
                "ByLayer",
                "ByBlock",
                "ByColor",
                "Plot style is locked to color in Color-Dependent (CTB) mode",
                "Global",
                "US Survey Inches",
                "US Survey Yards",
                "US Survey Miles",
                "Constraint status",
                "Unconstrained",
                "Partially constrained",
                "Fully constrained",
                "Over-constrained",
                "Construction geometry",
                "Dashed",
                "Distance name",
                "Distance description",
                "Angle name",
                "Angle description",
                "X name",
                "X description",
                "Y name",
                "Y description",
                "Label position",
                "Reference point",
                "End point",
                "Base location",
                "Startpoint",
            ] {
                let (message, attribute) = catalog_ids(source).expect(source);
                let label = loader.get_attr(message, attribute);
                assert!(!label.trim().is_empty(), "{source} in {language:?}");
                assert_ne!(label, source, "{source} in {language:?}");
            }
        }
    }

    #[test]
    fn block_editor_context_menu_labels_are_localized() {
        for language in [Language::PlPl, Language::ZhCn, Language::ZhTw] {
            let loader = FluentLanguageLoader::new("opencadstudio", "en-US".parse().unwrap());
            load_language(&loader, language).unwrap();
            for source in [
                "Edit Block",
                "Create Block",
                "Insert Block",
                "Parameter",
                "Line",
                "Edit block geometry",
                "Draw Order",
                "Pan",
                "Recent Input",
                "Base angle",
                "Frame",
                "RotateOnly",
                "Reposition",
                "sTretch",
                "CPolygon",
                "WPolygon",
                "Update Legend",
                "Align Point Cloud",
                "Adjust Point Clouds",
                "Compare Cloud with Surface",
                "Weed Point Cloud",
            ] {
                let (message, attribute) = catalog_ids(source).expect(source);
                let label = loader.get_attr(message, attribute);
                assert!(!label.trim().is_empty(), "{source} in {language:?}");
                assert_ne!(label, source, "{source} in {language:?}");
            }
            for (group, key, source) in [
                ("context-menu", "count", "Count"),
                ("context-menu", "scale", "Scale"),
                ("context-menu", "enter", "Enter"),
                ("bparameter-type", "base", "Base"),
                ("bparameter-type", "visibility", "Visibility"),
            ] {
                let label = loader.get_attr(group, key);
                assert!(
                    !label.is_empty() && label != source,
                    "{key} in {language:?}"
                );
            }
        }
    }

    #[test]
    fn flip_frame_error_uses_each_locale_catalog() {
        let source = "The block parameter frame is unavailable.";
        assert_eq!(
            catalog_ids(source),
            Some(("block-flip-frame-feedback", "unavailable"))
        );
        for language in Language::ALL
            .into_iter()
            .filter(|language| *language != Language::System)
        {
            let loader = FluentLanguageLoader::new("opencadstudio", "en-US".parse().unwrap());
            load_language(&loader, language).unwrap();
            let message = loader.get_attr("block-flip-frame-feedback", "unavailable");
            assert!(!message.is_empty(), "{language:?}");
            if language != Language::EnUs {
                assert_ne!(
                    message, source,
                    "{language:?} must not fall back to English"
                );
            }
        }
    }

    #[test]
    fn action_target_prompt_preserves_the_parameter_keyword_in_every_locale() {
        for language in Language::ALL
            .into_iter()
            .filter(|language| *language != Language::System)
        {
            let loader = FluentLanguageLoader::new("opencadstudio", "en-US".parse().unwrap());
            load_language(&loader, language).unwrap();
            let created = loader.get_attr("block-action-targets", "create-prompt");
            assert!(
                created.contains("Parameter") && created.contains("\"…\""),
                "{language:?}: {created}"
            );
            assert!(!loader
                .get_attr("block-action-targets", "create-stale")
                .is_empty());
            let prompt = loader.get_attr("block-action-targets", "prompt");
            assert!(prompt.contains("Parameter"), "{language:?}: {prompt}");
            assert!(prompt.contains("\"…\""), "{language:?}: {prompt}");
            let point = loader.get_attr("common", "point");
            let linear = loader.get_attr("common", "linear");
            let flip = loader.get_attr("block-history-kinds", "flip");
            for rendered in [&prompt, &created] {
                assert!(
                    [&point, &linear, &flip]
                        .iter()
                        .all(|label| rendered.contains(label.as_str())),
                    "{language:?}: {rendered}"
                );
            }
            assert!(!loader
                .get_attr("block-action-targets", "unique-point")
                .is_empty());
            for attribute in ["flip-prompt", "flip-create-prompt"] {
                let rendered = loader.get_attr("block-action-targets", attribute);
                assert!(
                    rendered.contains("Parameter")
                        && rendered.contains(&linear)
                        && rendered.contains(&flip),
                    "{language:?}: {rendered}"
                );
            }
            assert!(!loader
                .get_attr("block-action-targets", "flip-invalid")
                .is_empty());
        }
    }

    #[test]
    fn parameters_manager_footer_formats_both_counts_in_every_locale() {
        for language in Language::ALL
            .into_iter()
            .filter(|language| *language != Language::System)
        {
            let loader = FluentLanguageLoader::new("opencadstudio", "en-US".parse().unwrap());
            load_language(&loader, language).unwrap();
            let footer = format_attribute_with(
                &loader,
                "parameters-manager",
                "footer",
                &[("shown", "7"), ("total", "13")],
            )
            .expect("the localized footer must format");
            assert!(
                footer.contains('7') && footer.contains("13"),
                "{language:?}: {footer:?}"
            );
        }
    }

    #[rstest]
    #[case("action")]
    #[case("parameter")]
    #[case("edit-block")]
    #[case("save-block")]
    #[case("delete-block")]
    fn formatted_history_preserves_authored_values_in_every_locale(#[case] attribute: &str) {
        for language in Language::ALL
            .into_iter()
            .filter(|language| *language != Language::System)
        {
            let loader = FluentLanguageLoader::new("opencadstudio", "en-US".parse().unwrap());
            load_language(&loader, language).unwrap();
            for authored in [
                "Revert",
                "  Door { $label } \\ literal __ocs_fmt_0__ \n",
                "??? - ?",
            ] {
                let rendered = format_attribute_with(
                    &loader,
                    "block-formatted-history",
                    attribute,
                    &[("label", authored)],
                )
                .expect("history template must format without errors");
                assert!(
                    rendered.contains(authored),
                    "{language:?}/{attribute}: {rendered:?}"
                );
            }
        }
    }

    /// The lines of a report keep their indent, in English and translated.
    #[test]
    fn a_catalog_text_keeps_the_spaces_around_it() {
        let source = "  Handle {:X}: \"{}\"";
        assert!(catalog_ids(source).is_some());
        let line = translate_format(source, format!("  Handle {:X}: \"{}\"", 0x2A, "Door"));
        assert!(line.starts_with("  ") && !line.starts_with("   "), "{line:?}");
        assert!(line.contains("2A") && line.contains("Door"), "{line:?}");
        assert_eq!(with_spacing_of("  Alignment:", "Ausrichtung:".into()), "  Ausrichtung:");
        assert_eq!(with_spacing_of("Total: ", "Summe:".into()), "Summe: ");
        assert_eq!(with_spacing_of("Total", " Summe".into()), " Summe");
        assert_eq!(with_spacing_of("  Total", String::new()), "");
    }

    #[test]
    fn formatted_history_catalog_ids_exist_in_every_locale() {
        for language in Language::ALL
            .into_iter()
            .filter(|language| *language != Language::System)
        {
            let loader = FluentLanguageLoader::new("opencadstudio", "en-US".parse().unwrap());
            load_language(&loader, language).unwrap();
            for source in [
                "Move",
                "Scale",
                "Rotate",
                "Flip",
                "Stretch",
                "Polar Stretch",
                "Array",
                "Basepoint",
                "Lookup",
            ] {
                let (message, attribute) =
                    catalog_ids(source).expect("kind must have a Fluent key");
                assert!(!loader.get_attr(message, attribute).is_empty());
            }
            assert!(
                format_attribute_with(&loader, "block-formatted-history", "edit-block", &[])
                    .is_none()
            );
        }
    }

    #[rstest]
    #[case("prompt-selection", &["[Convert/Revert/Show/Hide]"][..])]
    #[case("prompt-operation", &["[Convert/Revert]", "<Convert>"][..])]
    #[case("choose-operation", &["Convert", "Revert", "Show", "Hide"][..])]
    fn construction_prompts_preserve_operation_keywords_in_every_locale(
        #[case] attribute: &str,
        #[case] tokens: &[&str],
    ) {
        for language in Language::ALL
            .into_iter()
            .filter(|language| *language != Language::System)
        {
            let loader = FluentLanguageLoader::new("opencadstudio", "en-US".parse().unwrap());
            load_language(&loader, language).expect("Fluent resources must parse");
            let translated = loader.get_attr("block-construction", attribute);
            for token in tokens {
                assert!(translated.contains(token), "{language:?}/{attribute}");
            }
            if attribute.starts_with("prompt-") {
                assert!(translated.starts_with("BCONSTRUCTION  "), "{language:?}");
            }
            if language != Language::EnUs {
                assert_ne!(loader.get_attr("block-construction", "revert"), "Revert");
            }
        }
    }

    #[test]
    fn action_bar_prompts_preserve_command_keywords_in_every_locale() {
        let prompts = [
            ("BACTIONBAR  [Show/Hide/Reset]:", "prompt-mode"),
            (
                "BACTIONBAR  Select a parameter, enter its name or [All] <Selected>:",
                "prompt-selected",
            ),
            (
                "BACTIONBAR  Select a parameter, enter its name or [All] <All>:",
                "prompt-all",
            ),
        ];
        for language in Language::ALL
            .into_iter()
            .filter(|language| *language != Language::System)
        {
            let loader = FluentLanguageLoader::new("opencadstudio", "en-US".parse().unwrap());
            load_language(&loader, language).expect("Fluent resources must parse");
            for (source, attribute) in prompts {
                assert_eq!(catalog_ids(source), Some(("block-action-bars", attribute)));
                let translated = loader.get_attr("block-action-bars", attribute);
                assert!(translated.starts_with("BACTIONBAR  "), "{language:?}");
                if attribute == "prompt-mode" {
                    assert!(translated.contains("[Show/Hide/Reset]"), "{language:?}");
                } else {
                    assert!(translated.contains("[All]"), "{language:?}");
                    if attribute == "prompt-all" {
                        assert!(translated.contains("<All>"), "{language:?}");
                    }
                    if language != Language::EnUs {
                        assert_ne!(translated, source, "{language:?}/{attribute}");
                    }
                }
            }
            for (attribute, keywords) in [
                ("choose-mode", &["Show", "Hide", "Reset"][..]),
                ("unique-parameter", &["All"][..]),
                ("enter-parameter", &["All"][..]),
                ("pick-endpoint", &["All"][..]),
            ] {
                let translated = loader.get_attr("block-action-bars", attribute);
                for keyword in keywords {
                    assert!(translated.contains(keyword), "{language:?}/{attribute}");
                }
            }
        }
    }

    /// The texts of the two SpaceMouse modes are translated in every catalog,
    /// and keep the mode names that the menu shows.
    #[test]
    fn the_spacemouse_mode_texts_are_translated_in_every_locale() {
        let texts = [
            ("2D (paper)", "2D"),
            ("2D (locked)", "2D"),
            ("Zoom with lift and press in 2D", "2D"),
            ("Paper sheets keep rotation locked.", ""),
            ("The 2D lock is on. Pick 3D to turn it off.", "3D"),
            ("2D lock turned off.", "2D"),
            (
                "Push or tilt to pan. Twist is ignored and rotation stays fixed.",
                "",
            ),
            (
                "Pan, zoom, and orbit model views. Paper sheets keep rotation locked.",
                "",
            ),
            ("Open drawings with the 2D lock on", "2D"),
        ];
        for language in Language::ALL
            .into_iter()
            .filter(|language| !matches!(language, Language::System | Language::EnUs))
        {
            let loader = FluentLanguageLoader::new("opencadstudio", "en-US".parse().unwrap());
            load_language(&loader, language).expect("Fluent resources must parse");
            for (source, name) in texts {
                let (message, attribute) = catalog_ids(source).expect(source);
                let text = loader.get_attr(message, attribute);
                assert_ne!(text, source, "{language:?}");
                assert!(text.contains(name), "{language:?}: {text}");
            }
        }
    }

    /// The messages of the DWF export are in every catalog: the dialog's
    /// title and the web notice name the format, the usage line keeps the
    /// command's own words, and the result line takes its five values.
    #[test]
    fn the_dwf_export_messages_are_in_every_catalog() {
        let result = "Exported: {}  {sheets} sheet(s), {bytes} bytes, {width:.1}×{height:.1} mm";
        let messages = [
            ("Export as DWF", ("common", "export-as-dwf")),
            (
                "DWF export is not available in the web version.",
                ("common", "dwf-export-is-not-available-in-the-web-version"),
            ),
            (
                "Usage: EXPORTDWF <file.dwf> [ALL]",
                ("plot", "usage-exportdwf-file-dwf-all"),
            ),
            (result, ("plot", "exported-sheets-bytes-size")),
        ];
        let values = format_values(
            result,
            "Exported: out/plan.dwf  3 sheet(s), 20480 bytes, 297.0×210.0 mm",
        )
        .expect("the result line gives its values back");
        assert_eq!(values, ["out/plan.dwf", "3", "20480", "297.0", "210.0"]);
        for language in Language::ALL
            .into_iter()
            .filter(|language| *language != Language::System)
        {
            let loader = FluentLanguageLoader::new("opencadstudio", "en-US".parse().unwrap());
            load_language(&loader, language).expect("Fluent resources must parse");
            for (source, ids) in messages {
                assert_eq!(catalog_ids(source), Some(ids), "{source}");
            }
            let title = loader.get_attr("common", "export-as-dwf");
            assert!(title.contains("DWF"), "{language:?}: {title}");
            let notice =
                loader.get_attr("common", "dwf-export-is-not-available-in-the-web-version");
            assert!(notice.contains("DWF"), "{language:?}: {notice}");
            let usage = loader.get_attr("plot", "usage-exportdwf-file-dwf-all");
            assert!(
                usage.contains("EXPORTDWF <") && usage.contains(".dwf> [ALL]"),
                "{language:?}: {usage}"
            );
            let mut line = loader.get_attr("plot", "exported-sheets-bytes-size");
            for (index, value) in values.iter().enumerate() {
                let marker = format!("__ocs_fmt_{index}__");
                assert!(line.contains(&marker), "{language:?}: {line}");
                line = line.replace(&marker, value);
            }
            assert!(line.contains("out/plan.dwf"), "{language:?}: {line}");
            assert!(line.contains("297.0×210.0 mm"), "{language:?}: {line}");
        }
    }

    #[test]
    fn block_grip_messages_render_in_every_locale_without_translating_authored_data() {
        let expected = BTreeSet::from(
            [
                "visibility-label",
                "visibility-value",
                "table-label",
                "table-row",
                "alignment",
                "flipped",
                "not-flipped",
            ]
            .map(String::from),
        );
        for language in Language::ALL
            .into_iter()
            .filter(|language| *language != Language::System)
        {
            let loader = FluentLanguageLoader::new("opencadstudio", "en-US".parse().unwrap());
            load_language(&loader, language).expect("Fluent resources must parse");
            let actual: BTreeSet<_> =
                loader.with_message_iter(&language.requested()[0], |messages| {
                    messages
                        .filter(|message| message.id.name == "block-grip")
                        .flat_map(|message| {
                            message
                                .attributes
                                .iter()
                                .map(|attribute| attribute.id.name.to_owned())
                        })
                        .collect()
                });
            assert_eq!(
                actual, expected,
                "{language:?}: messages must exist in this locale, not fall back"
            );
            let authored_state = "  Façade — مسافة — 距離 { $state } \\ literal ";
            let mode = loader.get_attr("common", "tangent");
            let args = [
                ("state", authored_state),
                ("row", "17"),
                ("mode", mode.as_str()),
            ]
            .into_iter()
            .collect();
            let render = |attribute: &str| {
                loader
                    .with_fluent_message_and_bundle("block-grip", |message, bundle| {
                        let pattern = message.get_attribute(attribute).unwrap();
                        let mut errors = Vec::new();
                        let text = bundle
                            .format_pattern(pattern.value(), Some(&args), &mut errors)
                            .into_owned();
                        assert!(errors.is_empty(), "{language:?}/{attribute}: {errors:?}");
                        text
                    })
                    .unwrap()
            };
            for attribute in &expected {
                assert!(!render(attribute).is_empty());
            }
            for attribute in ["base-state-label", "flipped-state-label"] {
                assert!(!loader.get_attr("block-flip", attribute).is_empty());
            }
            assert!(render("visibility-value").contains(authored_state));
            assert!(render("table-row").contains("17"));
            assert!(render("alignment").contains(&mode));
            if language != Language::EnUs {
                assert_ne!(render("visibility-label"), "Visibility state");
                assert_ne!(render("flipped"), "Flipped");
                assert_ne!(render("not-flipped"), "Not flipped");
            }
        }
    }

    #[test]
    fn lookup_help_preserves_interval_examples_in_every_locale() {
        for language in Language::ALL
            .into_iter()
            .filter(|language| *language != Language::System)
        {
            let loader = FluentLanguageLoader::new("opencadstudio", "en-US".parse().unwrap());
            load_language(&loader, language).expect("Fluent resources must parse");
            let args = [("closed", "[2,6]"), ("open", "(2,6]")]
                .into_iter()
                .collect();
            let rendered = loader
                .with_fluent_message_and_bundle("block-lookup", |message, bundle| {
                    let pattern = message.get_attribute("input-help").unwrap();
                    let mut errors = Vec::new();
                    let text = bundle
                        .format_pattern(pattern.value(), Some(&args), &mut errors)
                        .into_owned();
                    assert!(errors.is_empty(), "{language:?}: {errors:?}");
                    text
                })
                .unwrap();
            assert!(rendered.contains("[2,6]"), "{language:?}: {rendered}");
            assert!(rendered.contains("(2,6]"), "{language:?}: {rendered}");
            for attribute in ["invalid-table", "invalid-value", "incompatible-values"] {
                assert!(!loader.get_attr("block-lookup", attribute).is_empty());
            }
        }
    }

    /// The text style windows read in Hungarian: "Styles in use", and the
    /// MTEXT editor's oblique field named as the style manager names it
    /// (#2413).
    #[test]
    fn the_text_style_labels_are_hungarian() {
        let loader = FluentLanguageLoader::new("opencadstudio", "en-US".parse().unwrap());
        load_language(&loader, Language::HuHu).expect("Fluent resources must parse");
        assert_eq!(
            loader.get_attr("table-cmd", "styles-in-use"),
            "Használt stílusok"
        );
        assert_eq!(
            loader.get_attr("mtext-object-origin", "oblique"),
            loader.get_attr("style-manager", "oblique-angle")
        );
    }

    #[test]
    fn quick_access_and_floating_panel_texts_are_translated_in_every_locale() {
        const KEYS: &[&str] = &[
            "switch-windows",
            "center-layer",
            "user-interface",
            "no-open-drawings",
            "ucs-icon",
            "file-tabs",
            "layout-tabs",
            "command-line",
            "status-bar",
            "customize-qat",
            "more-commands",
            "show-below",
            "show-above",
            "qat-place-unavailable",
            "qat-new",
            "qat-open",
            "qat-save",
            "qat-save-as",
            "qat-plot",
            "qat-undo",
            "qat-redo",
            "qat-measure",
            "qat-batch-plot",
            "qat-match-properties",
            "qat-plot-preview",
            "qat-properties",
            "add-to-qat",
            "remove-from-qat",
            "add-to-my-tools",
            "remove-from-my-tools",
            "add-separator",
            "remove-separator",
            "qat-move-to-start",
            "qat-move-left",
            "qat-move-right",
            "qat-move-to-end",
            "qat-show-below",
            "qat-in-title-bar",
            "qat-before-tabs",
            "hide-qat",
            "return-to-ribbon",
            "float-title-side",
            "float-title-bottom",
            "floating-suffix",
        ];
        let english = FluentLanguageLoader::new("opencadstudio", "en-US".parse().unwrap());
        load_language(&english, Language::EnUs).expect("Fluent resources must parse");
        for language in Language::ALL
            .into_iter()
            .filter(|language| !matches!(language, Language::System | Language::EnUs))
        {
            let loader = FluentLanguageLoader::new("opencadstudio", "en-US".parse().unwrap());
            load_language(&loader, language).expect("Fluent resources must parse");
            for key in KEYS {
                let text = loader.get_attr("ribbon-menu", key);
                assert!(!text.is_empty(), "{language:?}: {key}");
                assert_ne!(
                    text,
                    english.get_attr("ribbon-menu", key),
                    "{language:?}: {key} is still English"
                );
            }
            // The suffix follows a panel name: no quotes from the source.
            let suffix = loader.get_attr("ribbon-menu", "floating-suffix");
            assert!(!suffix.contains('"'), "{language:?}: {suffix}");
        }
    }

    #[test]
    fn donation_text_is_translated_in_every_locale() {
        for language in Language::ALL
            .into_iter()
            .filter(|language| *language != Language::System)
        {
            let loader = FluentLanguageLoader::new("opencadstudio", "en-US".parse().unwrap());
            load_language(&loader, language).expect("Fluent resources must parse");
            let attributes: BTreeSet<String> =
                loader.with_message_iter(&language.requested()[0], |messages| {
                    messages
                        .filter(|message| message.id.name == "donation")
                        .flat_map(|message| {
                            message
                                .attributes
                                .iter()
                                .map(|attr| attr.id.name.to_owned())
                        })
                        .collect()
                });
            assert_eq!(
                attributes,
                BTreeSet::from(["title", "heading", "body", "decline"].map(String::from))
            );
            for attribute in attributes {
                assert!(!loader.get_attr("donation", &attribute).is_empty());
            }
        }
    }

    #[test]
    fn every_catalog_covers_and_formats_the_source_catalog() {
        let loader = FluentLanguageLoader::new("opencadstudio", "en-US".parse().unwrap());
        load_language(&loader, Language::EnUs).expect("English Fluent resources must parse");
        let keys = |loader: &FluentLanguageLoader, language: Language| {
            loader.with_message_iter(&language.requested()[0], |messages| {
                let entries: Vec<_> = messages
                    .flat_map(|message| {
                        std::iter::once((message.id.name.to_owned(), String::new())).chain(
                            message.attributes.iter().map(|attribute| {
                                (message.id.name.to_owned(), attribute.id.name.to_owned())
                            }),
                        )
                    })
                    .collect();
                let unique: BTreeSet<_> = entries.iter().cloned().collect();
                assert_eq!(
                    entries.len(),
                    unique.len(),
                    "duplicate keys in {language:?}"
                );
                unique
            })
        };
        let source = keys(&loader, Language::EnUs);
        assert!(!source.is_empty());

        let english = Localizations::get("en-US/opencadstudio.ftl").unwrap();
        let english = std::str::from_utf8(&english.data).unwrap();
        let variables: Vec<_> = english
            .split('$')
            .skip(1)
            .map(|tail| {
                tail.split(|ch: char| !ch.is_ascii_alphanumeric() && ch != '_' && ch != '-')
                    .next()
                    .unwrap()
            })
            .collect();
        let args = variables.into_iter().map(|name| (name, 2)).collect();
        let render = |loader: &FluentLanguageLoader, message: &str, attribute: &str| {
            loader
                .with_fluent_message_and_bundle(message, |fluent_message, bundle| {
                    let pattern = if attribute.is_empty() {
                        fluent_message.value()
                    } else {
                        fluent_message
                            .get_attribute(attribute)
                            .map(|attr| attr.value())
                    };
                    pattern
                        .map(|pattern| {
                            let mut errors = Vec::new();
                            let text = bundle.format_pattern(pattern, Some(&args), &mut errors);
                            assert!(errors.is_empty(), "{message}.{attribute}: {errors:?}");
                            text.into_owned()
                        })
                        .unwrap_or_default()
                })
                .unwrap()
        };
        let markers = |text: &str| -> BTreeSet<String> {
            text.split("__ocs_")
                .skip(1)
                .filter_map(|tail| tail.split_once("__").map(|(marker, _)| marker.to_owned()))
                .collect()
        };
        for language in Language::ALL.into_iter().filter(|l| *l != Language::System) {
            let resource =
                Localizations::get(&format!("{}/opencadstudio.ftl", language.requested()[0]))
                    .unwrap();
            let text = std::str::from_utf8(&resource.data).unwrap();
            if let Err((_, errors)) = fluent_syntax::parser::parse(text) {
                panic!("Invalid Fluent syntax in {language:?}: {errors:?}");
            }
            let localized = FluentLanguageLoader::new("opencadstudio", "en-US".parse().unwrap());
            load_language(&localized, language).expect("Fluent resources must parse");
            let actual = keys(&localized, language);
            let extra: Vec<_> = actual.difference(&source).collect();
            assert!(extra.is_empty(), "extra keys in {language:?}: {extra:?}");
            let missing: Vec<_> = source.difference(&actual).collect();
            assert!(
                missing.is_empty(),
                "{} missing keys in {language:?}: {:?}",
                missing.len(),
                &missing[..missing.len().min(10)]
            );
            for (message, attribute) in &source {
                let expected = render(&loader, message, attribute);
                let translated = render(&localized, message, attribute);
                assert_eq!(
                    markers(&translated),
                    markers(&expected),
                    "{language:?}: {message}.{attribute}"
                );
                assert_eq!(
                    translated.is_empty(),
                    expected.is_empty(),
                    "{language:?}: {message}.{attribute}"
                );
            }
        }
    }

    #[test]
    fn greek_language_setting_round_trips() {
        let loader = FluentLanguageLoader::new("opencadstudio", "en-US".parse().unwrap());
        load_language(&loader, Language::ElGr).expect("Greek Fluent resources must parse");
        assert_eq!(loader.get_attr("language", "greek"), "Ελληνικά");
        assert_eq!(serde_json::to_string(&Language::ElGr).unwrap(), "\"el-GR\"");
    }

    #[test]
    fn cached_labels_match_the_loader_in_every_locale() {
        let sources = ["Import Styles", "Existing", "Ok", "Paused"];
        let cache = RefCell::new(LanguageLabelMap::default());
        for (index, language) in Language::ALL.into_iter().enumerate() {
            let loader = FluentLanguageLoader::new("opencadstudio", "en-US".parse().unwrap());
            load_language(&loader, language).expect("every embedded locale must load");
            let generation = index as u64;
            for source in sources {
                let (message_id, attribute_id) =
                    catalog_ids(source).unwrap_or_else(|| panic!("{source} is a catalog source"));
                let label = cached_translation_with(
                    &loader,
                    &cache,
                    language,
                    generation,
                    source,
                    message_id,
                    attribute_id,
                );
                assert_eq!(
                    label,
                    loader.get_attr(message_id, attribute_id),
                    "{source} in {language:?}"
                );
                // A repeat call must serve the exact same &'static str allocation.
                let again = cached_translation_with(
                    &loader,
                    &cache,
                    language,
                    generation,
                    source,
                    message_id,
                    attribute_id,
                );
                assert!(std::ptr::eq(label, again));
            }
        }
    }

    #[test]
    fn a_new_language_rerenders_and_reuses_per_language_memo_without_clearing() {
        let english = FluentLanguageLoader::new("opencadstudio", "en-US".parse().unwrap());
        load_language(&english, Language::EnUs).expect("English Fluent resources must parse");
        let chinese = FluentLanguageLoader::new("opencadstudio", "en-US".parse().unwrap());
        load_language(&chinese, Language::ZhCn).expect("Chinese Fluent resources must parse");
        let cache = RefCell::new(LanguageLabelMap::default());
        let source = "Home";
        let english_label = cached_translation_with(
            &english,
            &cache,
            Language::EnUs,
            0,
            source,
            "ribbon-tab",
            "home",
        );
        let chinese_label = cached_translation_with(
            &chinese,
            &cache,
            Language::ZhCn,
            1,
            source,
            "ribbon-tab",
            "home",
        );
        let english_again = cached_translation_with(
            &english,
            &cache,
            Language::EnUs,
            2,
            source,
            "ribbon-tab",
            "home",
        );
        assert_eq!(english_label, "Home");
        assert_eq!(chinese_label, chinese.get_attr("ribbon-tab", "home"));
        assert_ne!(
            english_label, chinese_label,
            "the memo must serve the active language"
        );
        assert!(
            std::ptr::eq(english_label, english_again),
            "switching back to a previously visited language must reuse its allocation without leaking again"
        );
    }

    /// Every `tr!` call with literal ids in the workspace must name a message
    /// (and attribute) of the en-US catalog.
    #[test]
    fn tr_ids_exist_in_catalog() {
        fn literal(s: &str) -> Option<(&str, &str)> {
            let s = s.trim_start().strip_prefix('"')?;
            let end = s.find('"')?;
            let id = &s[..end];
            let is_id = !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
            is_id.then(|| (id, &s[end + 1..]))
        }
        fn scan(dir: &std::path::Path, loader: &FluentLanguageLoader, missing: &mut Vec<String>) {
            for entry in std::fs::read_dir(dir).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    if !matches!(path.file_name().and_then(|n| n.to_str()), Some("target" | ".git")) {
                        scan(&path, loader, missing);
                    }
                    continue;
                }
                if path.extension().and_then(|e| e.to_str()) != Some("rs") {
                    continue;
                }
                let text = std::fs::read_to_string(&path).unwrap();
                for (at, _) in text.match_indices("tr!(") {
                    let before = text[..at].chars().next_back();
                    if before.is_some_and(|c| c.is_alphanumeric() || c == '_') {
                        continue;
                    }
                    let Some((id, rest)) = literal(&text[at + 4..]) else {
                        continue;
                    };
                    let attr = rest
                        .trim_start()
                        .strip_prefix(',')
                        .and_then(literal)
                        .map(|(attr, _)| attr);
                    let found = match attr {
                        Some(attr) => loader.has_attr(id, attr),
                        None => loader.has(id),
                    };
                    if !found {
                        missing.push(format!("{}: {id} {}", path.display(), attr.unwrap_or("")));
                    }
                }
            }
        }
        let loader = FluentLanguageLoader::new("opencadstudio", "en-US".parse().unwrap());
        load_language(&loader, Language::EnUs).expect("Fluent resources must parse");
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut missing = Vec::new();
        for dir in ["src", "crates", "tests"] {
            scan(&root.join(dir), &loader, &mut missing);
        }
        assert!(missing.is_empty(), "tr! ids missing from en-US:\n{}", missing.join("\n"));
    }

    #[test]
    fn switching_language_bumps_the_generation() {
        let loader = FluentLanguageLoader::new("opencadstudio", "en-US".parse().unwrap());
        let before = LANGUAGE_GENERATION.load(Ordering::Acquire);
        switch_language(&loader, Language::DeDe).expect("German Fluent resources must parse");
        assert!(LANGUAGE_GENERATION.load(Ordering::Acquire) > before);
    }

    #[test]
    fn option_groups_invalidate_when_language_generation_changes() {
        record_option_groups_with_gen(10, "Select [Yes/No]:", "Select [Oui/Non]:");
        assert_eq!(
            source_option_at_gen(10, "Select [Oui/Non]:", "Oui").as_deref(),
            Some("Yes")
        );
        assert_eq!(source_option_at_gen(11, "Select [Oui/Non]:", "Oui"), None);
    }
}
