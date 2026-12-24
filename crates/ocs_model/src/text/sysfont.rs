// System TrueType/OpenType font discovery.
//
// Wraps a `fontdb` database loaded with the user's installed system fonts so
// the rest of the app can (a) list available font families for the text-style
// picker and (b) borrow a face's raw bytes to extract glyph outlines (see the
// TTF glyph engine). LFF stroke fonts stay separate — this is purely the
// TrueType side of the renderer.
//
// The web build has no installed fonts to scan (`load_system_fonts` finds
// nothing on wasm), so the database is instead populated at runtime with the
// Noto subsets `web_font` fetches (#141): each completed fetch is registered
// via [`register_web_font`], and a static alias table maps the common
// office/CAD families (Arial, Cambria, …) onto that Noto set so styles naming
// them resolve to filled TTF glyphs instead of falling back to LFF strokes.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock, RwLock};

#[derive(Clone)]
struct FileFace {
    id: fontdb::ID,
    family: String,
}

struct SysFonts {
    db: Mutex<fontdb::Database>,
    /// Sorted, de-duplicated family names for the picker and name resolution.
    /// `Arc`-shared so per-miss resolution snapshots bump a refcount instead
    /// of cloning every family String; replaced wholesale on font loads.
    families: Mutex<std::sync::Arc<Vec<String>>>,
    /// Installed face file name (lower-case) → its exact face and family.
    /// A drawing references a TrueType style by *file* name, so this is what
    /// makes such a style resolve — see [`family_for_reference`]. Files a host
    /// registers at run time join it ([`register_font_file`]). Retaining the ID
    /// also lets ETRANSMIT distinguish two faces that share a family.
    by_file: Mutex<HashMap<String, FileFace>>,
    /// Drawing-relative resolved path → exact face, preventing preserved
    /// same-named fonts in different folders from replacing one another.
    #[cfg(not(target_arch = "wasm32"))]
    by_path: Mutex<HashMap<std::path::PathBuf, FileFace>>,
    /// Lazily cloned snapshot shared with `usvg::Options::fontdb`, cleared
    /// whenever new fonts are loaded into `db`.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    snapshot: Mutex<Option<std::sync::Arc<fontdb::Database>>>,
}

static FONTS: OnceLock<SysFonts> = OnceLock::new();

/// Loads the installed fonts into `db`. fontdb finds none on Android, whose
/// fonts sit in `/system/fonts` under their own family names.
#[cfg(not(target_arch = "wasm32"))]
pub fn load_installed_fonts(db: &mut fontdb::Database) {
    #[cfg(target_os = "android")]
    {
        db.load_fonts_dir("/system/fonts");
        db.set_sans_serif_family("Roboto");
        db.set_serif_family("Noto Serif");
        db.set_monospace_family("Droid Sans Mono");
    }
    #[cfg(not(target_os = "android"))]
    db.load_system_fonts();
}

/// A cosmic-text font system over the installed fonts.
#[cfg(not(target_arch = "wasm32"))]
pub fn new_font_system() -> cosmic_text::FontSystem {
    #[cfg(target_os = "android")]
    {
        let mut db = fontdb::Database::new();
        load_installed_fonts(&mut db);
        // ponytail: fixed fallback locale; read the device's when CJK fallback order matters.
        cosmic_text::FontSystem::new_with_locale_and_db("en-US".into(), db)
    }
    #[cfg(not(target_os = "android"))]
    cosmic_text::FontSystem::new()
}

fn fonts() -> &'static SysFonts {
    FONTS.get_or_init(|| {
        // No system fonts to scan on the web — the database is filled from the
        // fetched Noto subsets instead (see `register_web_font`).
        #[cfg(not(target_arch = "wasm32"))]
        let db = {
            let mut db = fontdb::Database::new();
            load_installed_fonts(&mut db);
            // TrueType files dropped into the Fonts folder resolve like
            // installed ones, as the folder's SHX fonts already do (#925).
            for dir in crate::text::font_repo::fonts_dir()
                .into_iter()
                .chain(crate::text::font_repo::support_folders())
            {
                db.load_fonts_dir(dir);
            }
            let ids: Vec<fontdb::ID> = db.faces().map(|face| face.id).collect();
            adopt_legacy_family_names(&mut db, &ids);
            db
        };
        #[cfg(target_arch = "wasm32")]
        let db = fontdb::Database::new();

        let mut by_file: HashMap<String, FileFace> = HashMap::new();
        for face in db.faces() {
            let Some((family, _)) = face.families.first() else {
                continue;
            };
            // Remember every face file: a DWG style names the file, and the
            // family inside it is usually a different string. A bold or italic
            // file (`GOTHICB.TTF`) names that face of its family.
            if let fontdb::Source::File(path) = &face.source {
                if let Some(name) = path.file_name() {
                    by_file
                        .entry(name.to_string_lossy().to_ascii_lowercase())
                        .or_insert_with(|| FileFace {
                            id: face.id,
                            family: face_family(face, family),
                        });
                }
            }
        }
        let families = family_names(&db);
        SysFonts {
            db: Mutex::new(db),
            families: Mutex::new(std::sync::Arc::new(families)),
            by_file: Mutex::new(by_file),
            #[cfg(not(target_arch = "wasm32"))]
            by_path: Mutex::new(HashMap::new()),
            snapshot: Mutex::new(None),
        }
    })
}

fn invalidate_fontdb_snapshot(sys: &SysFonts) {
    *sys.snapshot.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// Returns a lazily cloned `Arc<fontdb::Database>` snapshot containing system,
/// drawing, and runtime-registered fonts for consumers like `usvg`.
pub fn fontdb_snapshot() -> std::sync::Arc<fontdb::Database> {
    let sys = fonts();
    if let Some(existing) = sys
        .snapshot
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .cloned()
    {
        return existing;
    }
    let cloned = std::sync::Arc::new(sys.db.lock().unwrap_or_else(|e| e.into_inner()).clone());
    *sys.snapshot.lock().unwrap_or_else(|e| e.into_inner()) = Some(std::sync::Arc::clone(&cloned));
    cloned
}

/// `family` naming `face` itself: with the [`STYLE_SEP`] style of a bold or
/// italic face.
fn face_family(face: &fontdb::FaceInfo, family: &str) -> String {
    let b = if face.weight.0 >= fontdb::Weight::SEMIBOLD.0 {
        "b"
    } else {
        ""
    };
    let i = if face.style != fontdb::Style::Normal {
        "i"
    } else {
        ""
    };
    if b.is_empty() && i.is_empty() {
        family.to_string()
    } else {
        format!("{family}{STYLE_SEP}{b}{i}")
    }
}

/// Give each face of `ids` that its typographic family (name 16) folds into
/// a wider family the family name it has for Windows and for drawings too
/// (name 1), first: Arial Narrow is condensed "Arial" by name 16 and "Arial
/// Narrow" by name 1. A text style naming its file, or `\fArial Narrow`, then
/// finds that face instead of the wider family's regular one; the
/// typographic name stays, so the face is still one of that family's. Only a
/// face of another width or weight than regular and bold can differ, so only
/// those are read. A renamed face goes back into `db` under a new id.
fn adopt_legacy_family_names(db: &mut fontdb::Database, ids: &[fontdb::ID]) {
    for &id in ids {
        let Some(face) = db.face(id) else {
            continue;
        };
        if face.stretch == fontdb::Stretch::Normal && matches!(face.weight.0, 400 | 700) {
            continue;
        }
        let Some(Some(legacy)) = db.with_face_data(id, legacy_family_name) else {
            continue;
        };
        let Some(face) = db.face(id) else {
            continue;
        };
        if face
            .families
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case(&legacy))
        {
            continue;
        }
        let mut info = face.clone();
        info.families
            .insert(0, (legacy, fontdb::Language::English_UnitedStates));
        db.remove_face(id);
        db.push_face_info(info);
    }
}

/// The family a face names for Windows (name 1), in US English when it has it.
fn legacy_family_name(data: &[u8], index: u32) -> Option<String> {
    let face = ttf_parser::Face::parse(data, index).ok()?;
    let names: Vec<_> = face
        .names()
        .into_iter()
        .filter(|name| name.name_id == ttf_parser::name_id::FAMILY && name.is_unicode())
        .collect();
    names
        .iter()
        .find(|name| name.language_id == 0x0409)
        .or(names.first())
        .and_then(|name| name.to_string())
}

/// For a family name that a face carries ahead of its typographic family
/// (see [`adopt_legacy_family_names`]): that typographic family with the
/// face's width and weight, which is how a font system that knows the face
/// only by its typographic family finds it (`Arial`, condensed, for `Arial
/// Narrow`). `None` for any other family.
pub fn typographic_face(family: &str) -> Option<(String, fontdb::Stretch, fontdb::Weight)> {
    let resolved = canonical_family_name(family)?;
    let canonical = split_style(&resolved).0;
    let db = fonts().db.lock().unwrap_or_else(|e| e.into_inner());
    let face = db.face(db.query(&fontdb::Query {
        families: &[fontdb::Family::Name(canonical)],
        ..Default::default()
    })?)?;
    let (first, _) = face.families.first()?;
    let (typographic, _) = face.families.get(1)?;
    first
        .eq_ignore_ascii_case(canonical)
        .then(|| (typographic.clone(), face.stretch, face.weight))
}

/// Sorted, de-duplicated family names of every face currently in `db`.
fn family_names(db: &fontdb::Database) -> Vec<String> {
    let mut families: Vec<String> = db
        .faces()
        .filter_map(|face| face.families.first().map(|(name, _)| name.clone()))
        .collect();
    families.sort_by_cached_key(|n| n.to_lowercase());
    families.dedup();
    families
}

/// All known system font families, sorted case-insensitively, de-duped. On the
/// web this is the fetched Noto set, so it grows as fetches complete.
pub fn families() -> Vec<String> {
    (**fonts()
        .families
        .lock()
        .unwrap_or_else(|e| e.into_inner()))
    .clone()
}

/// Refcounted snapshot of [`families`] for callers that only read (length
/// checks, coverage scans): no per-family `String` clones on the hit path.
pub(crate) fn families_snapshot() -> std::sync::Arc<Vec<String>> {
    std::sync::Arc::clone(
        &fonts().families.lock().unwrap_or_else(|e| e.into_inner()),
    )
}

/// Sans families aliased to the Noto stand-in on the web.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
static SANS_ALIASES: &[&str] = &[
    "Arial",
    "Calibri",
    "DejaVu Sans",
    "Helvetica",
    "Liberation Sans",
    "Segoe UI",
    "Tahoma",
    "Verdana",
];

/// Serif families aliased on the web; they prefer Noto Serif when such a
/// subset is ever fetched and otherwise degrade to Noto Sans.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
static SERIF_ALIASES: &[&str] = &[
    "Book Antiqua",
    "Cambria",
    "Constantia",
    "DejaVu Serif",
    "Garamond",
    "Georgia",
    "Liberation Serif",
    "Palatino Linotype",
    "Times New Roman",
];

/// Preferred stand-in families for an alias request (lowercase), in order.
/// `None` when the name is not a known alias. Pure table lookup, so it is unit
/// tested on every platform even though only the web resolution path uses it.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
fn alias_targets(family_lower: &str) -> Option<&'static [&'static str]> {
    const SANS: &[&str] = &["Noto Sans"];
    const SERIF: &[&str] = &["Noto Serif", "Noto Sans"];
    if SANS_ALIASES
        .iter()
        .any(|alias| alias.eq_ignore_ascii_case(family_lower))
    {
        Some(SANS)
    } else if SERIF_ALIASES
        .iter()
        .any(|alias| alias.eq_ignore_ascii_case(family_lower))
    {
        Some(SERIF)
    } else {
        None
    }
}

/// First alias stand-in that `known` reports as available. `known` receives
/// candidate family names; on the live path it scans the registered families.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
fn alias_resolution(family_lower: &str, known: impl Fn(&str) -> bool) -> Option<&'static str> {
    alias_targets(family_lower)?
        .iter()
        .copied()
        .find(|t| known(t))
}

/// Append the alias names to a family list when the sans stand-in is present
/// (every fetched subset carries the Latin face, so one successful fetch makes
/// all aliases resolvable). Pure, so the picker behaviour is unit testable.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
fn merge_web_aliases(families: &mut Vec<String>) {
    if !families.iter().any(|f| f.eq_ignore_ascii_case("Noto Sans")) {
        return;
    }
    families.extend(
        SANS_ALIASES
            .iter()
            .chain(SERIF_ALIASES.iter())
            .map(|name| name.to_string()),
    );
    families.sort_by_cached_key(|n| n.to_lowercase());
    families.dedup();
}

/// Families offered by the text-style picker's "System fonts" list: installed
/// fonts natively; on the web the fetched Noto families plus the common
/// office/CAD family names that stand in via them.
pub fn picker_families() -> Vec<String> {
    #[cfg(target_arch = "wasm32")]
    {
        let mut families = families();
        merge_web_aliases(&mut families);
        families
    }
    #[cfg(not(target_arch = "wasm32"))]
    families()
}

fn canonical_cache() -> &'static Mutex<HashMap<String, Option<String>>> {
    static CACHE: OnceLock<Mutex<HashMap<String, Option<String>>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Requested family → its face at each weight asked for so far.
type FaceIds = HashMap<String, Vec<(fontdb::Weight, Option<fontdb::ID>)>>;

fn face_id_cache() -> &'static RwLock<FaceIds> {
    static CACHE: OnceLock<RwLock<FaceIds>> = OnceLock::new();
    CACHE.get_or_init(Default::default)
}

/// Names resolve against the fonts loaded so far: called after fonts join the
/// database.
fn forget_resolved_names() {
    canonical_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clear();
    face_id_cache()
        .write()
        .unwrap_or_else(|e| e.into_inner())
        .clear();
}

/// Resolve a requested family name to the canonical installed system family name (with exact case).
///
/// Memoised: `resolve_font` calls this once per word on the MTEXT
/// measure hot path for inline-`\f` TTF runs, and `Face::resolve` re-runs it
/// immediately after — the underlying fontdb query plus linear family scans are
/// not free. The cache keys on the raw request string. Results are stable for
/// the process lifetime on desktop; on the web the cache is cleared whenever a
/// fetched Noto subset joins the database, because earlier `None` resolutions
/// (font still in flight) must not stick.
pub fn canonical_family_name(family: &str) -> Option<String> {
    // A styled name keeps its style on the canonical family.
    if family.contains(STYLE_SEP) {
        let asked = FaceName::parse(family);
        return canonical_family_name(asked.family).map(|c| {
            let found = FaceName::parse(&c);
            FaceName {
                family: found.family,
                stands_for: asked.stands_for.or(found.stands_for),
                bold: asked.bold || found.bold,
                italic: asked.italic || found.italic,
            }
            .to_string()
        });
    }
    if let Some(hit) = canonical_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(family)
    {
        return hit.clone();
    }
    let resolved = canonical_family_name_uncached(family);
    canonical_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(family.to_string(), resolved.clone());
    resolved
}

/// Normalize a requested TrueType family or file reference (already lower-cased)
/// for alias and metric-twin lookup: strip any directory and `.ttf`/`.otf`/`.ttc`
/// extension, then strip trailing legacy Windows code-page suffixes (`Arial Tur`,
/// `Times New Roman CE`, …). `.shx` names are left untouched so they never match
/// TrueType twins.
fn normalize_family_key(family_lower: &str) -> &str {
    let trimmed = family_lower.trim();
    let without_ext = if let Some(base) = trimmed.rsplit(['/', '\\']).next() {
        base.strip_suffix(".ttf")
            .or_else(|| base.strip_suffix(".otf"))
            .or_else(|| base.strip_suffix(".ttc"))
            .unwrap_or(trimmed)
    } else {
        trimmed
    };
    let without_ext = without_ext.trim();
    for suffix in [" tur", " ce", " cyr", " greek", " baltic"] {
        if let Some(stem) = without_ext.strip_suffix(suffix) {
            return stem.trim_end();
        }
    }
    without_ext
}

/// Ordered candidate families for common Windows/macOS TrueType fonts on
/// desktop hosts (especially Linux without proprietary Microsoft core fonts).
/// The requested family itself is tried first so hosts that have it (Windows,
/// macOS, or Linux with `ttf-ms-fonts`) always use the exact face; otherwise
/// the closest installed metric-compatible free twin keeps line widths and
/// avoids silently degrading TrueType styles to single-stroke `standard.lff`.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
fn desktop_metric_twins(key: &str) -> Option<&'static [&'static str]> {
    match key {
        "arial" | "arialbd" | "ariali" | "arialbi" | "helvetica" => Some(&[
            "Arial",
            "Liberation Sans",
            "Arimo",
            "Nimbus Sans",
            "TeX Gyre Heros",
            "DejaVu Sans",
            "Noto Sans",
        ]),
        "arial unicode ms" | "arialuni" => Some(&[
            "Arial Unicode MS",
            "Arial",
            "Liberation Sans",
            "Noto Sans",
            "DejaVu Sans",
        ]),
        "arial narrow" | "arialn" | "arialnb" | "arialni" | "arialnbi" => Some(&[
            "Arial Narrow",
            "Liberation Sans Narrow",
            "Nimbus Sans Narrow",
            "TeX Gyre Heros Cn",
            "Liberation Sans",
            "DejaVu Sans",
            "Noto Sans",
        ]),
        "times new roman" | "times" | "timesbd" | "timesi" | "timesbi" => Some(&[
            "Times New Roman",
            "Liberation Serif",
            "Tinos",
            "Nimbus Roman",
            "TeX Gyre Termes",
            "DejaVu Serif",
            "Noto Serif",
            "Noto Sans",
        ]),
        "courier new" | "courier" | "cour" | "courbd" | "couri" | "courbi" => Some(&[
            "Courier New",
            "Liberation Mono",
            "Cousine",
            "Nimbus Mono PS",
            "TeX Gyre Cursor",
            "DejaVu Sans Mono",
            "Noto Sans Mono",
        ]),
        "calibri" | "calibrib" | "calibrii" | "calibriz" => Some(&[
            "Calibri",
            "Carlito",
            "Liberation Sans",
            "DejaVu Sans",
            "Noto Sans",
        ]),
        "cambria" | "cambriab" | "cambriai" | "cambriaz" => Some(&[
            "Cambria",
            "Caladea",
            "Liberation Serif",
            "DejaVu Serif",
            "Noto Serif",
            "Noto Sans",
        ]),
        "tahoma" | "tahomabd" => Some(&["Tahoma", "DejaVu Sans", "Liberation Sans", "Noto Sans"]),
        "verdana" | "verdanab" | "verdanai" | "verdanaz" => {
            Some(&["Verdana", "DejaVu Sans", "Liberation Sans", "Noto Sans"])
        }
        "segoe ui" | "segoeui" | "segoeuib" | "segoeuii" | "segoeuiz" => {
            Some(&["Segoe UI", "Liberation Sans", "DejaVu Sans", "Noto Sans"])
        }
        "georgia" | "georgiab" | "georgiai" | "georgiaz" => Some(&[
            "Georgia",
            "Gelasio",
            "Liberation Serif",
            "DejaVu Serif",
            "Noto Serif",
        ]),
        "century gothic" | "gothic" | "gothicb" | "gothici" | "gothicbi" => Some(&[
            "Century Gothic",
            "URW Gothic",
            "TeX Gyre Adventor",
            "Liberation Sans",
            "DejaVu Sans",
            "Noto Sans",
        ]),
        _ => None,
    }
}

/// Whether a font file of [`desktop_metric_twins`] (already lower-cased, as a
/// drawing names it) holds the bold and the italic face of its family.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
fn file_style(file_lower: &str) -> (bool, bool) {
    match normalize_family_key(file_lower) {
        "arialbd" | "arialnb" | "timesbd" | "courbd" | "calibrib" | "cambriab" | "tahomabd"
        | "verdanab" | "segoeuib" | "georgiab" | "gothicb" => (true, false),
        "ariali" | "arialni" | "timesi" | "couri" | "calibrii" | "cambriai" | "verdanai"
        | "segoeuii" | "georgiai" | "gothici" => (false, true),
        "arialbi" | "arialnbi" | "timesbi" | "courbi" | "calibriz" | "cambriaz" | "verdanaz"
        | "segoeuiz" | "georgiaz" | "gothicbi" => (true, true),
        _ => (false, false),
    }
}

/// First desktop metric-twin candidate that `known` reports as available.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
fn desktop_twin_resolution(family_lower: &str, known: impl Fn(&str) -> bool) -> Option<&'static str> {
    let key = normalize_family_key(family_lower);
    desktop_metric_twins(key)?
        .iter()
        .copied()
        .find(|t| known(t))
}

/// The TrueType face that a PostScript font file of older drawings
/// (`romb____.pfb`) stands for.
struct PostScriptFace {
    /// The family the TrueType edition of the font is installed under.
    family: &'static str,
    /// The common family nearest to it, for hosts without that edition.
    nearest: &'static str,
    bold: bool,
    italic: bool,
}

/// The face meant by `reference` when it names one of the PostScript fonts
/// that drafting programs shipped, by file name with or without a folder.
fn postscript_face(reference: &str) -> Option<PostScriptFace> {
    let file = reference.trim().rsplit(['/', '\\']).next()?.to_ascii_lowercase();
    let stem = file.strip_suffix(".pfb")?.trim_end_matches('_');
    const SERIF: &str = "Times New Roman";
    const SANS: &str = "Arial";
    let (family, nearest, bold, italic) = match stem {
        "cibt" => ("CityBlueprint", SANS, false, false),
        "cobt" => ("CountryBlueprint", SANS, false, false),
        "eur" => ("EuroRoman", SERIF, false, false),
        "euro" => ("EuroRoman", SERIF, false, true),
        "par" => ("PanRoman", SERIF, false, false),
        "rom" => ("Romantic", SERIF, false, false),
        "romb" => ("Romantic", SERIF, true, false),
        "romi" => ("Romantic", SERIF, false, true),
        "sas" => ("SansSerif", SANS, false, false),
        "sasb" => ("SansSerif", SANS, true, false),
        "sasbo" => ("SansSerif", SANS, true, true),
        "saso" => ("SansSerif", SANS, false, true),
        "suf" => ("SuperFrench", SERIF, false, false),
        "te" => ("Technic", SANS, false, false),
        "teb" => ("Technic", SANS, true, false),
        "tel" => ("TechnicLite", SANS, false, false),
        _ => return None,
    };
    Some(PostScriptFace {
        family,
        nearest,
        bold,
        italic,
    })
}

/// The installed family that draws `face`: its own TrueType edition, whose
/// bold cut may be a family of its own (`RomanticBold`), else the nearest
/// common one.
fn postscript_family(face: &PostScriptFace, families: &[String]) -> Option<String> {
    let installed = |name: &str| {
        families
            .iter()
            .find(|family| family.eq_ignore_ascii_case(name))
            .cloned()
    };
    if face.bold && !face.italic {
        let own = [format!("{}Bold", face.family), format!("{} Bold", face.family)];
        if let Some(found) = own.iter().find_map(|name| installed(name)) {
            return Some(found);
        }
    }
    let family = installed(face.family).or_else(|| canonical_family_name_uncached(face.nearest))?;
    Some(styled_family(&family, face.bold, face.italic).unwrap_or(family))
}

fn canonical_family_name_uncached(family: &str) -> Option<String> {
    // Snapshot so the families lock is never held across the db lock below
    // (`register_web_font` takes them in the opposite order, scoped).
    let families = fonts()
        .families
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();

    // 0. A PostScript font file names no installed family: the font it holds
    //    is drawn by its TrueType edition or by the nearest common face.
    if let Some(face) = postscript_face(family) {
        return postscript_family(&face, &families);
    }

    // 1. Try exact match first. fontdb also matches a face's localized
    //    names (`宋体` for SimSun), while `families` lists each face by its
    //    first (English) name, so answer with that one (#4296).
    let query = fontdb::Query {
        families: &[fontdb::Family::Name(family)],
        ..Default::default()
    };
    let first_name = {
        let db = fonts().db.lock().unwrap_or_else(|e| e.into_inner());
        db.query(&query).map(|id| {
            db.face(id)
                .and_then(|face| face.families.first())
                .map_or_else(|| family.to_string(), |(name, _)| name.clone())
        })
    };
    if let Some(first_name) = first_name {
        if let Some(canonical) = families
            .iter()
            .find(|&f| f.eq_ignore_ascii_case(&first_name))
        {
            return Some(canonical.clone());
        }
        return Some(first_name);
    }

    // 2. Try case-insensitive match on the families we have
    if let Some(matched) = families.iter().find(|&f| f.eq_ignore_ascii_case(family)) {
        return Some(matched.clone());
    }

    // 3. Match common prefixes / variations and normalized keys (stripping
    //    TrueType extensions or legacy Windows code-page suffixes like
    //    "Arial Tur").
    let family_lower = family.to_lowercase();
    let normalized = normalize_family_key(&family_lower);
    if normalized != family_lower {
        if let Some(matched) = families
            .iter()
            .find(|&f| f.eq_ignore_ascii_case(normalized))
        {
            return Some(matched.clone());
        }
    }

    let alias = match normalized {
        "arialn" => Some("Arial Narrow"),
        "gothic" => Some("Century Gothic"),
        "times" => Some("Times New Roman"),
        "cour" => Some("Courier New"),
        _ => None,
    };

    if let Some(alias_name) = alias {
        if let Some(matched) = families
            .iter()
            .find(|&f| f.eq_ignore_ascii_case(alias_name))
        {
            return Some(matched.clone());
        }
    }

    // 3b. Swiss 721 is Bitstream's Helvetica: without it, a free Helvetica
    //     clone keeps the text's widths. The condensed cut (`Swis721 Cn BT`,
    //     `swissc*.ttf`) only takes a narrow face, so lines still fit.
    if normalized.starts_with("swis721") || normalized.starts_with("swiss") {
        let condensed = normalized.starts_with("swissc")
            || normalized.split_whitespace().any(|word| word == "cn");
        let twins: &[&str] = if condensed {
            &[
                "TeX Gyre Heros Cn",
                "Nimbus Sans Narrow",
                "Arial Narrow",
                "Liberation Sans Narrow",
            ]
        } else {
            &[
                "TeX Gyre Heros",
                "Nimbus Sans",
                "Helvetica",
                "Arial",
                "Liberation Sans",
            ]
        };
        for twin in twins {
            if let Some(matched) = families.iter().find(|&f| f.eq_ignore_ascii_case(twin)) {
                return Some(matched.clone());
            }
        }
    }

    // 3c. Desktop: common Windows/macOS TrueType families (Arial, Times New
    //     Roman, Courier New, …) stand in via installed metric-compatible free
    //     clones (Liberation / Croscore / Nimbus / DejaVu / Noto) when the
    //     proprietary face is absent, instead of falling back to single-stroke
    //     `standard.lff`.
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(target) = desktop_twin_resolution(&family_lower, |name| {
        families.iter().any(|f| f.eq_ignore_ascii_case(name))
    }) {
        if let Some(matched) = families.iter().find(|&f| f.eq_ignore_ascii_case(target)) {
            let drawn = FaceName {
                family: matched,
                stands_for: Original::with_twin(normalized, target),
                bold: false,
                italic: false,
            }
            .to_string();
            // The file of a bold or italic face (`arialbd.ttf`) asks for that
            // face of the stand-in too.
            let (bold, italic) = file_style(normalized);
            return Some(styled_family(&drawn, bold, italic).unwrap_or(drawn));
        }
    }

    // 4. Web: the common office/CAD families the client cannot have installed
    //    stand in via the fetched Noto set (#141). Runs before the fuzzy prefix
    //    match so "Arial" can never drift onto an arbitrary Noto name.
    #[cfg(target_arch = "wasm32")]
    if let Some(target) = alias_resolution(normalized, |name| {
        families.iter().any(|f| f.eq_ignore_ascii_case(name))
    }) {
        if let Some(matched) = families.iter().find(|&f| f.eq_ignore_ascii_case(target)) {
            return Some(matched.clone());
        }
    }

    // 5. Try matching prefix/subset case-insensitively. Require at least 3
    //    chars so a 1–2 letter request can't grab an arbitrary family by the
    //    first iteration order. Iterating sorted keeps the pick deterministic.
    if family_lower.len() >= 3 {
        let mut candidates: Vec<&String> = families
            .iter()
            .filter(|&f| {
                let f_low = f.to_lowercase();
                f_low.starts_with(&family_lower) || family_lower.starts_with(&f_low)
            })
            .collect();
        candidates.sort();
        if let Some(matched) = candidates.first() {
            return Some((*matched).clone());
        }
    }

    None
}

/// A common font that free fonts copy the advance widths of, so that they can
/// stand in for it without moving a line break.
///
/// The widths agree at the same em size, but a text height is the height of
/// the capital A, and that one the free fonts do not copy: Liberation Sans's
/// is 1409 units where Arial's is 1466. Text in a stand-in therefore takes
/// its em size from the font it stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Original {
    Arial,
    TimesNewRoman,
    CourierNew,
    Calibri,
    Cambria,
    Georgia,
}

impl Original {
    /// Every original, with the letter that names it after [`STYLE_SEP`].
    const ALL: [(Self, char); 6] = [
        (Self::Arial, 'A'),
        (Self::TimesNewRoman, 'T'),
        (Self::CourierNew, 'C'),
        (Self::Calibri, 'L'),
        (Self::Cambria, 'M'),
        (Self::Georgia, 'G'),
    ];

    /// The original that `twin`, drawn for a request of `key` (see
    /// [`desktop_metric_twins`]), copies the widths of.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    fn with_twin(key: &str, twin: &str) -> Option<Self> {
        let (original, twins): (Self, &[&str]) = match *desktop_metric_twins(key)?.first()? {
            "Arial" | "Arial Unicode MS" => (
                Self::Arial,
                &["Liberation Sans", "Arimo", "Nimbus Sans", "TeX Gyre Heros"],
            ),
            // Arial Narrow has Arial's heights.
            "Arial Narrow" => (
                Self::Arial,
                &["Liberation Sans Narrow", "Nimbus Sans Narrow", "TeX Gyre Heros Cn"],
            ),
            "Times New Roman" => (
                Self::TimesNewRoman,
                &["Liberation Serif", "Tinos", "Nimbus Roman", "TeX Gyre Termes"],
            ),
            "Courier New" => (
                Self::CourierNew,
                &["Liberation Mono", "Cousine", "Nimbus Mono PS", "TeX Gyre Cursor"],
            ),
            "Calibri" => (Self::Calibri, &["Carlito"]),
            "Cambria" => (Self::Cambria, &["Caladea"]),
            "Georgia" => (Self::Georgia, &["Gelasio"]),
            _ => return None,
        };
        twins
            .iter()
            .any(|t| t.eq_ignore_ascii_case(twin))
            .then_some(original)
    }

    /// The top of the capital A in this font, as a fraction of the em.
    pub fn capital_ratio(self, bold: bool, italic: bool) -> f32 {
        let units = match self {
            Self::Arial => 1466.0,
            Self::TimesNewRoman if bold && !italic => 1384.0,
            Self::TimesNewRoman => 1387.0,
            Self::CourierNew if bold => 1213.0,
            Self::CourierNew => 1170.0,
            Self::Calibri => 1300.0,
            Self::Cambria => 1381.0,
            Self::Georgia => 1439.0,
        };
        units / 2048.0
    }
}

/// The parts of a resolved family name: the installed family, the font it
/// stands for, and the face of it that is asked for.
struct FaceName<'a> {
    family: &'a str,
    stands_for: Option<Original>,
    bold: bool,
    italic: bool,
}

impl<'a> FaceName<'a> {
    fn parse(name: &'a str) -> Self {
        let (family, style) = name.split_once(STYLE_SEP).unwrap_or((name, ""));
        Self {
            family,
            stands_for: Original::ALL
                .into_iter()
                .find(|(_, letter)| style.contains(*letter))
                .map(|(original, _)| original),
            bold: style.contains('b'),
            italic: style.contains('i'),
        }
    }
}

impl std::fmt::Display for FaceName<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.family)?;
        if self.stands_for.is_none() && !self.bold && !self.italic {
            return Ok(());
        }
        write!(f, "{STYLE_SEP}")?;
        for (original, letter) in Original::ALL {
            if self.stands_for == Some(original) {
                write!(f, "{letter}")?;
            }
        }
        f.write_str(if self.bold { "b" } else { "" })?;
        f.write_str(if self.italic { "i" } else { "" })
    }
}

/// The font that the installed family of the resolved name `name` stands for,
/// when it copies that font's widths.
pub fn stands_for(name: &str) -> Option<Original> {
    FaceName::parse(name).stands_for
}

/// Separator between a family and what a resolved name says about it: the
/// font it stands for ([`Original`]) and the face a [`styled_family`] name
/// asks for; a control character no family name contains.
pub const STYLE_SEP: char = '\u{2}';

/// A [`styled_family`] name split into the family and whether it asks for
/// the bold and the italic face. A plain family asks for neither.
pub fn split_style(name: &str) -> (&str, bool, bool) {
    let name = FaceName::parse(name);
    (name.family, name.bold, name.italic)
}

/// The family name that draws `family`'s own bold and/or italic face — a
/// separate face, often a separate file (`GOTHICB.TTF`) — wherever a family
/// name goes (glyph outlines, shaping, PDF embedding). Only what the
/// installed faces really have is asked for; `None` when they have neither,
/// so the caller keeps the plain family.
pub fn styled_family(family: &str, bold: bool, italic: bool) -> Option<String> {
    let (_, was_bold, was_italic) = split_style(family);
    let (bold, italic) = (bold || was_bold, italic || was_italic);
    if !bold && !italic {
        return None;
    }
    let resolved = canonical_family_name(family)?;
    let FaceName {
        family: canonical,
        stands_for,
        ..
    } = FaceName::parse(&resolved);
    let db = fonts().db.lock().unwrap_or_else(|e| e.into_inner());
    let face = db.face(db.query(&fontdb::Query {
        families: &[fontdb::Family::Name(canonical)],
        weight: if bold {
            fontdb::Weight::BOLD
        } else {
            fontdb::Weight::NORMAL
        },
        style: if italic {
            fontdb::Style::Italic
        } else {
            fontdb::Style::Normal
        },
        ..Default::default()
    })?)?;
    let bold = bold && face.weight.0 >= fontdb::Weight::SEMIBOLD.0;
    let italic = italic && face.style != fontdb::Style::Normal;
    (bold || italic).then(|| {
        FaceName {
            family: canonical,
            stands_for,
            bold,
            italic,
        }
        .to_string()
    })
}

/// Resolve a family name to a concrete face id (regular weight/style, or
/// the face a [`styled_family`] name asks for).
fn face_id(family: &str) -> Option<fontdb::ID> {
    face_id_weighted(family, fontdb::Weight::NORMAL)
}

/// Resolve a family name to a concrete face id at the requested weight
/// (e.g. bold runs). Falls back through fontdb's fuzzy matching, so a
/// family without a bold face still resolves — to its regular face.
///
/// Memoised: a text run asks for its face each time it is measured and each
/// time it is laid out, and the query walks every installed face while it holds
/// the database lock, so the threads that open a drawing would wait in line
/// for it.
fn face_id_weighted(family: &str, weight: fontdb::Weight) -> Option<fontdb::ID> {
    let known = |ids: &FaceIds| {
        let (_, id) = *ids.get(family)?.iter().find(|(at, _)| *at == weight)?;
        Some(id)
    };
    if let Some(id) = known(&face_id_cache().read().unwrap_or_else(|e| e.into_inner())) {
        return id;
    }
    let resolved = canonical_family_name(family)?;
    let (canonical, bold, italic) = split_style(&resolved);
    // Stored before the database lock is released: a font that joins the
    // database afterwards clears this answer, never misses it.
    let db = fonts().db.lock().unwrap_or_else(|e| e.into_inner());
    #[cfg(test)]
    tests::FACE_QUERIES.set(tests::FACE_QUERIES.get() + 1);
    let id = db.query(&fontdb::Query {
        families: &[fontdb::Family::Name(canonical)],
        weight: if bold { fontdb::Weight::BOLD } else { weight },
        style: if italic {
            fontdb::Style::Italic
        } else {
            fontdb::Style::Normal
        },
        ..Default::default()
    });
    let mut ids = face_id_cache().write().unwrap_or_else(|e| e.into_inner());
    if known(&ids).is_none() {
        ids.entry(family.to_string()).or_default().push((weight, id));
    }
    id
}

/// The file name (lower case) of the installed face of exactly `family` —
/// no stand-in family — in the bold and italic asked for, or `None`.
pub fn face_file(family: &str, bold: bool, italic: bool) -> Option<String> {
    let db = fonts().db.lock().unwrap_or_else(|e| e.into_inner());
    let id = db.query(&fontdb::Query {
        families: &[fontdb::Family::Name(family)],
        weight: if bold {
            fontdb::Weight::BOLD
        } else {
            fontdb::Weight::NORMAL
        },
        style: if italic {
            fontdb::Style::Italic
        } else {
            fontdb::Style::Normal
        },
        ..Default::default()
    })?;
    match &db.face(id)?.source {
        fontdb::Source::File(path) => {
            Some(path.file_name()?.to_string_lossy().to_ascii_lowercase())
        }
        _ => None,
    }
}

/// Borrow the raw face bytes for `family` and run `f` over them. The byte slice
/// is only valid inside the closure, so callers extract everything they need
/// (e.g. flattened glyph outlines) before returning. `index` is the face index
/// within a TrueType collection. Returns `None` if the family is unknown.
pub fn with_face_data<T>(family: &str, f: impl FnOnce(&[u8], u32) -> T) -> Option<T> {
    let id = face_id(family)?;
    fonts()
        .db
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .with_face_data(id, f)
}

/// Borrow the raw face bytes for `family` at `weight` (see
/// [`face_id_weighted`]). The PDF exporter uses this to embed the bold face
/// for bold runs instead of faux-stroking the regular one.
pub fn with_face_data_weighted<T>(
    family: &str,
    weight: fontdb::Weight,
    f: impl FnOnce(&[u8], u32) -> T,
) -> Option<T> {
    let id = face_id_weighted(family, weight)?;
    fonts()
        .db
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .with_face_data(id, f)
}

/// Original bytes and file name of an explicitly resolved TrueType/OpenType
/// face for ETRANSMIT. A file-name reference is preferred; a family reference
/// must match exactly, never one of the renderer's metric-compatible aliases.
/// On the web only host-registered file bytes qualify, so a fetched Noto
/// substitute is never mislabeled as the drawing's original proprietary font.
pub fn transmittal_face(
    reference: &str,
    bold: bool,
    italic: bool,
) -> Option<(String, Vec<u8>)> {
    // `@Family` names the vertical-writing use of the same face.
    let reference = reference.strip_prefix('@').unwrap_or(reference);
    let explicit = file_face(reference);
    #[cfg(target_arch = "wasm32")]
    if explicit.is_none() {
        return None;
    }
    let family = explicit.as_ref().map(|face| face.family.clone());
    #[cfg(not(target_arch = "wasm32"))]
    let family = family.or_else(|| {
        canonical_family_name(reference).filter(|family| family.eq_ignore_ascii_case(reference))
    });
    let id = if let Some(face) = explicit {
        // A file reference identifies these exact bytes, even when another
        // installed face has the same family and weight.
        face.id
    } else {
        let family = family?;
        let (base, was_bold, was_italic) = split_style(&family);
        fonts()
            .db
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .query(&fontdb::Query {
                families: &[fontdb::Family::Name(base)],
                weight: if bold || was_bold {
                    fontdb::Weight::BOLD
                } else {
                    fontdb::Weight::NORMAL
                },
                style: if italic || was_italic {
                    fontdb::Style::Italic
                } else {
                    fontdb::Style::Normal
                },
                ..Default::default()
            })?
    };
    let db = fonts().db.lock().unwrap_or_else(|e| e.into_inner());
    let face = db.face(id)?;
    let file_name = match &face.source {
        fontdb::Source::File(path) => path.file_name()?.to_string_lossy().into_owned(),
        _ => reference
            .rsplit(['/', '\\'])
            .next()
            .filter(|name| name.contains('.'))?
            .to_string(),
    };
    let bytes = db.with_face_data(id, |data, _| data.to_vec())?;
    Some((file_name, bytes))
}

/// The family of the installed face whose file is named `name` — a bare file
/// name or any path to one, matched case-insensitively.
fn file_face(name: &str) -> Option<FileFace> {
    let file = name.rsplit(['/', '\\']).next()?.trim();
    if file.is_empty() {
        return None;
    }
    fonts()
        .by_file
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&file.to_ascii_lowercase())
        .cloned()
}

pub fn family_for_file(name: &str) -> Option<String> {
    file_face(name).map(|face| face.family)
}

/// The installed family a drawing's font reference names, or `None` when
/// nothing installed answers to it.
///
/// A DWG text style stores the TrueType font *file* (`GOST2304_TypeA_italic.ttf`,
/// sometimes with a directory), which is what the style resolves by; the family name
/// lives inside the file and is usually not the same string. Inline `\f` codes
/// carry either form, so both are tried.
pub fn family_for_reference(reference: &str) -> Option<String> {
    let reference = reference.trim();
    if reference.is_empty() {
        return None;
    }
    // `@Family` names the vertical-writing use of a face, which Windows offers
    // only for a face that covers an East Asian code page: text set in it
    // uses that face, and the `@` name of any other face names no font.
    if let Some(face) = reference.strip_prefix('@') {
        let family = family_for_reference(face)?;
        return with_face_data(&family, covers_east_asian_code_page)?.then_some(family);
    }
    // The file name is exact; the family lookup ends in a prefix/subset match
    // that a longer file name loses to (`ISOCPEUI.TTF` would take `ISOCP`), so
    // an installed face file answers first.
    family_for_file(reference).or_else(|| canonical_family_name(reference))
}

/// Whether a face's OS/2 table lists a Japanese, Chinese or Korean code page
/// (bits 17 to 21 of `ulCodePageRange1`).
fn covers_east_asian_code_page(data: &[u8], index: u32) -> bool {
    let Ok(face) = ttf_parser::RawFace::parse(data, index) else {
        return false;
    };
    let Some(code_pages) = face
        .table(ttf_parser::Tag::from_bytes(b"OS/2"))
        .and_then(|os2| os2.get(78..82))
    else {
        return false;
    };
    u32::from_be_bytes([code_pages[0], code_pages[1], code_pages[2], code_pages[3]]) & 0x003E_0000
        != 0
}

/// Resolve a file-valued font reference against its owning drawing before the
/// global basename/family fallback. This is what lets Preserve packages carry
/// same-named TrueType files in different source-relative folders.
pub fn family_for_reference_at(reference: &str, base: Option<&std::path::Path>) -> Option<String> {
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(path) = crate::text::font_repo::font_file_path(reference, base) {
        let path = std::path::PathBuf::from(path);
        let path = std::fs::canonicalize(&path).unwrap_or(path);
        if let Some(face) = fonts()
            .by_path
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&path)
            .cloned()
        {
            return Some(face.family);
        }
    }
    #[cfg(target_arch = "wasm32")]
    let _ = base;
    family_for_reference(reference)
}

/// Whether `family` matches an installed system font (case-insensitive via
/// fontdb's own matching).
pub fn has_family(family: &str) -> bool {
    face_id(family).is_some()
}

/// Web: add a fetched font's bytes (a Noto subset, see `web_font`) to the
/// database so family-name resolution starts finding it. Fetches land after
/// the first text layout pass, so the family list is rebuilt and the
/// canonical-name memo cleared — negative resolutions from while the font was
/// in flight must not stick. Callers invalidate the glyph caches separately
/// (`ttf_glyph::clear_fallback_cache`).
///
/// Faces may repeat across subsets (every file carries the Latin face, and the
/// CJK collections repeat it per language); `family_names` de-duplicates the
/// list, and fontdb picks one of the identical Latin faces per query.
#[cfg(target_arch = "wasm32")]
pub fn register_web_font(bytes: &[u8]) {
    let sys = fonts();
    let names = {
        let mut db = sys.db.lock().unwrap_or_else(|e| e.into_inner());
        db.load_font_data(bytes.to_vec());
        family_names(&db)
        // db lock released before the families lock is taken — the resolution
        // path takes them in the opposite order.
    };
    *sys.families.lock().unwrap_or_else(|e| e.into_inner()) = std::sync::Arc::new(names);
    invalidate_fontdb_snapshot(sys);
    forget_resolved_names();
}

/// Add a font file a host supplies at run time (the `font_register` control
/// op): its faces join the database and `file_name` resolves to the family of
/// the first face, so a text style naming that file finds it. Returns that
/// family and the number of faces the file added, or `None` when the bytes
/// hold no face fontdb can read. Like [`register_web_font`], the family list
/// is rebuilt and the canonical-name memo cleared; callers invalidate the glyph
/// caches and re-layout text.
pub fn register_font_file(file_name: &str, bytes: &[u8]) -> Option<(String, usize)> {
    let file = file_name.rsplit(['/', '\\']).next()?.trim();
    if file.is_empty() {
        return None;
    }
    let sys = fonts();
    let (id, family, faces, names) = {
        let mut db = sys.db.lock().unwrap_or_else(|e| e.into_inner());
        let before: std::collections::HashSet<fontdb::ID> = db.faces().map(|f| f.id).collect();
        db.load_font_data(bytes.to_vec());
        let loaded: Vec<fontdb::ID> = db
            .faces()
            .map(|face| face.id)
            .filter(|id| !before.contains(id))
            .collect();
        adopt_legacy_family_names(&mut db, &loaded);
        let added: Vec<(fontdb::ID, String)> = db
            .faces()
            .filter(|face| !before.contains(&face.id))
            .filter_map(|face| {
                face.families
                    .first()
                    .map(|(name, _)| (face.id, name.clone()))
            })
            .collect();
        let (id, family) = added.first()?.clone();
        (id, family, added.len(), family_names(&db))
    };
    sys.by_file
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(
            file.to_ascii_lowercase(),
            FileFace {
                id,
                family: family.clone(),
            },
        );
    *sys.families.lock().unwrap_or_else(|e| e.into_inner()) = std::sync::Arc::new(names);
    invalidate_fontdb_snapshot(sys);
    forget_resolved_names();
    #[cfg(not(target_arch = "wasm32"))]
    crate::text::ttf_glyph::register_shaper_font_bytes(bytes.to_vec());
    crate::text::ttf_glyph::clear_fallback_cache();
    Some((family, faces))
}

/// Register TrueType/OpenType files referenced by a drawing, beside it, and in
/// ancestor `Fonts` folders. Source-relative Preserve paths are included, not
/// just the flat and Structured package defaults.
#[cfg(not(target_arch = "wasm32"))]
pub fn load_drawing_fonts(base: Option<&std::path::Path>, doc: &document::Document) {
    static LOADED: OnceLock<Mutex<std::collections::HashSet<std::path::PathBuf>>> = OnceLock::new();

    let is_face_file = |path: &std::path::Path| {
        path.extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| {
                ["ttf", "otf", "ttc"]
                    .iter()
                    .any(|candidate| extension.eq_ignore_ascii_case(candidate))
            })
    };
    // Only the font files right beside the drawing, never its folder: a
    // recursive scan walks unrelated projects and linked shares (#4852).
    let mut dirs: Vec<_> = base
        .and_then(|base| std::fs::read_dir(base).ok())
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .map(|entry| entry.path())
        .filter(|path| is_face_file(path))
        .chain(crate::text::font_repo::packaged_font_dirs(base))
        .collect();
    for style in doc.text_styles.iter() {
        for reference in [&style.font_file, &style.true_type_font] {
            if !is_face_file(std::path::Path::new(reference)) {
                continue;
            }
            // The named file only: its folder may be huge or a share (#4852).
            if let Some(file) = crate::paths::resolve_image_file(reference, base) {
                dirs.push(std::path::PathBuf::from(file));
            }
        }
    }
    let dirs: Vec<_> = dirs
        .into_iter()
        .filter(|dir| dir.is_dir() || dir.is_file())
        .map(|dir| std::fs::canonicalize(&dir).unwrap_or(dir))
        .collect();
    if dirs.is_empty() {
        return;
    }
    let loaded = LOADED.get_or_init(Default::default);
    let mut loaded = loaded.lock().unwrap_or_else(|e| e.into_inner());
    let dirs: Vec<_> = dirs
        .into_iter()
        .filter(|dir| loaded.insert(dir.clone()))
        .collect();
    if dirs.is_empty() {
        return;
    }

    let sys = fonts();
    let (added, names) = {
        let mut db = sys.db.lock().unwrap_or_else(|e| e.into_inner());
        let before: std::collections::HashSet<fontdb::ID> =
            db.faces().map(|face| face.id).collect();
        for dir in &dirs {
            crate::text::ttf_glyph::load_font_path(&mut db, dir);
        }
        let loaded: Vec<fontdb::ID> = db
            .faces()
            .map(|face| face.id)
            .filter(|id| !before.contains(id))
            .collect();
        adopt_legacy_family_names(&mut db, &loaded);
        let added: Vec<(String, std::path::PathBuf, FileFace)> = db
            .faces()
            .filter(|face| !before.contains(&face.id))
            .filter_map(|face| {
                let fontdb::Source::File(path) = &face.source else {
                    return None;
                };
                let file = path.file_name()?.to_string_lossy().to_ascii_lowercase();
                let resolved = std::fs::canonicalize(path).unwrap_or_else(|_| path.clone());
                let (family, _) = face.families.first()?;
                Some((
                    file,
                    resolved,
                    FileFace {
                        id: face.id,
                        family: face_family(face, family),
                    },
                ))
            })
            .collect();
        (added, family_names(&db))
    };
    if added.is_empty() {
        return;
    }
    {
        let mut by_file = sys.by_file.lock().unwrap_or_else(|e| e.into_inner());
        for (file, path, face) in added {
            // A drawing's own font file wins over an installed file with the
            // same name, just as drawing-relative SHX lookup wins. The exact
            // resolved path remains available for owner-relative resolution.
            by_file.insert(file, face.clone());
            sys.by_path
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(path, face);
        }
        *sys.families.lock().unwrap_or_else(|e| e.into_inner()) = std::sync::Arc::new(names);
    }
    invalidate_fontdb_snapshot(sys);
    forget_resolved_names();
    crate::text::ttf_glyph::register_shaper_font_dirs(&dirs);
    crate::text::ttf_glyph::clear_fallback_cache();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Older drawings name the PostScript fonts of their time by file. Such a
    /// text draws in the TrueType edition of the font, or in the common face
    /// nearest to it, not in a thin pen font.
    #[test]
    fn a_postscript_font_file_draws_in_an_outline_face() {
        let _one = one_at_a_time();
        let face = postscript_face("ROMB____.PFB").unwrap();
        assert_eq!((face.family, face.bold, face.italic), ("Romantic", true, false));
        assert!(postscript_face(r"C:\fonts\sasbo___.pfb").is_some_and(|f| f.bold && f.italic));
        assert!(postscript_face("romans.shx").is_none());
        assert!(postscript_face("unknown_.pfb").is_none());

        // The font's own TrueType edition wins where it is installed.
        let own = [String::from("Romantic"), String::from("RomanticBold")];
        assert_eq!(postscript_family(&face, &own).as_deref(), Some("RomanticBold"));

        // Otherwise the nearest common face, in the same cut.
        for (file, nearest) in [
            ("rom_____.pfb", "Times New Roman"),
            ("sas_____.pfb", "Arial"),
        ] {
            assert_eq!(
                family_for_reference(file),
                canonical_family_name(nearest),
                "{file}"
            );
        }
        let bold = canonical_family_name("Times New Roman")
            .and_then(|family| styled_family(&family, true, false));
        if bold.is_some() {
            assert_eq!(family_for_reference("ROMB____.PFB"), bold);
        }
    }

    /// The drawing's folder gives only the font files right beside it: no
    /// subfolder and no linked share is scanned (#4852).
    #[cfg(unix)]
    #[test]
    fn drawing_fonts_do_not_scan_unrelated_directories() {
        let _one = one_at_a_time();
        let root = std::env::temp_dir().join(format!(
            "ocs-font-scan-regression-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let base = root.join("drawing");
        let external = root.join("external");
        std::fs::create_dir_all(base.join("Fonts")).unwrap();
        std::fs::create_dir_all(base.join("unrelated")).unwrap();
        std::fs::create_dir_all(&external).unwrap();
        let bytes = include_bytes!("../../../../web/fonts/greek.ttf");
        let flat = base.join("Regression-Flat.ttf");
        let packaged = base.join("Fonts/Regression-Packaged.ttf");
        let nested = base.join("unrelated/Regression-Nested.ttf");
        let linked = external.join("Regression-Linked.ttf");
        for path in [&flat, &packaged, &nested, &linked] {
            std::fs::write(path, bytes).unwrap();
        }
        std::os::unix::fs::symlink(&external, base.join("network_share")).unwrap();

        load_drawing_fonts(Some(&base), &document::Document::new());

        {
            let registered = fonts().by_path.lock().unwrap_or_else(|e| e.into_inner());
            let loaded = |path: &std::path::Path| {
                registered.contains_key(&std::fs::canonicalize(path).unwrap())
            };
            assert!(loaded(&flat), "the font beside the drawing");
            assert!(loaded(&packaged), "the font in its Fonts folder");
            assert!(!loaded(&nested), "an unrelated subfolder was scanned");
            assert!(!loaded(&linked), "a linked folder was followed");
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// The tests here share the font database and its caches with each
    /// other, and one of them poisons the database lock on purpose: they
    /// run one at a time.
    fn one_at_a_time() -> std::sync::MutexGuard<'static, ()> {
        static TESTS: Mutex<()> = Mutex::new(());
        TESTS.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// A host-registered file resolves by its file name — any case, bare or
    /// with a path — to the family inside it; bytes without a face are refused
    /// and leave nothing behind.
    #[test]
    fn registered_font_file_resolves_by_file_name() {
        let _one = one_at_a_time();
        let bytes = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../web/fonts/greek.ttf"))
            .expect("bundled web font");
        let (family, faces) =
            register_font_file("C:\\Fonts\\HostRegistered-Test.ttf", &bytes).expect("a face");
        assert!(faces >= 1);
        assert!(!family.is_empty());
        assert_eq!(
            family_for_reference("hostregistered-test.TTF").as_deref(),
            Some(family.as_str())
        );
        assert_eq!(
            family_for_reference("fonts/HostRegistered-Test.ttf").as_deref(),
            Some(family.as_str())
        );
        assert!(has_family(&family));
        let (file_name, packaged) =
            transmittal_face("fonts/HostRegistered-Test.ttf", false, false).unwrap();
        assert_eq!(file_name, "HostRegistered-Test.ttf");
        assert_eq!(packaged, bytes);

        assert_eq!(register_font_file("Broken-Test.ttf", b"not a font"), None);
        assert_eq!(family_for_reference("Broken-Test.ttf"), None);
        assert_eq!(register_font_file("", &bytes), None);
    }

    thread_local! {
        /// How many times this thread searched the font database for a face.
        pub(super) static FACE_QUERIES: std::cell::Cell<usize> =
            const { std::cell::Cell::new(0) };
    }

    /// A drawing's texts ask for the same few faces over and over: the
    /// database is not searched each time, and a name that had no face finds
    /// it once new fonts have joined. Tests beside this one can store the
    /// answer first or clear it, so the searches are few and not a fixed count.
    #[test]
    fn a_face_is_remembered_until_fonts_join() {
        let _one = one_at_a_time();
        let bytes = renamed_face(b"Oncextest", false);
        assert!(!has_family("Oncextest"));
        register_font_file("OnceFace-Test.ttf", &bytes).expect("a face");
        let before = FACE_QUERIES.get();
        let italic = format!("Oncextest{STYLE_SEP}i");
        for _ in 0..100 {
            assert!(has_family("Oncextest"));
            assert!(has_family(&italic));
            assert!(with_face_data_weighted("Oncextest", fontdb::Weight::BOLD, |_, _| ()).is_some());
        }
        let searches = FACE_QUERIES.get() - before;
        assert!(searches < 30, "300 questions took {searches} searches");
    }

    /// `bytes` (a font) as a condensed face: its width class set to condensed
    /// and its name table replaced by one that names the family `legacy`
    /// (name 1) and the wider typographic family `typographic` (name 16), as
    /// Arial Narrow does ("Arial Narrow" and "Arial").
    fn condensed_face(bytes: &[u8], legacy: &str, typographic: &str) -> Vec<u8> {
        let u16_at = |at: usize| u16::from_be_bytes([bytes[at], bytes[at + 1]]) as usize;
        let u32_at = |at: usize| {
            u32::from_be_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]) as usize
        };
        let record = |tag: &[u8; 4]| {
            (0..u16_at(4))
                .map(|table| 12 + 16 * table)
                .find(|&at| &bytes[at..at + 4] == tag)
                .expect("the table is in the font")
        };
        let mut out = bytes.to_vec();
        let os2 = u32_at(record(b"OS/2") + 8);
        out[os2 + 6..os2 + 8].copy_from_slice(&3u16.to_be_bytes());

        let postscript: String = legacy.chars().filter(|c| !c.is_whitespace()).collect();
        let names = [
            (1u16, legacy),
            (2, "Regular"),
            (4, legacy),
            (6, postscript.as_str()),
            (16, typographic),
            (17, "Narrow"),
        ];
        let mut table = Vec::new();
        let mut strings = Vec::new();
        for value in [0u16, names.len() as u16, (6 + 12 * names.len()) as u16] {
            table.extend_from_slice(&value.to_be_bytes());
        }
        for (id, text) in names {
            let encoded: Vec<u8> = text.encode_utf16().flat_map(u16::to_be_bytes).collect();
            for value in [3u16, 1, 0x0409, id, encoded.len() as u16, strings.len() as u16] {
                table.extend_from_slice(&value.to_be_bytes());
            }
            strings.extend(encoded);
        }
        table.extend(strings);
        while out.len() % 4 != 0 {
            out.push(0);
        }
        let name = record(b"name");
        let at = out.len() as u32;
        out[name + 8..name + 12].copy_from_slice(&at.to_be_bytes());
        out[name + 12..name + 16].copy_from_slice(&(table.len() as u32).to_be_bytes());
        out.extend(table);
        out
    }

    /// A face its typographic family (name 16) folds into a wider family, as
    /// Arial Narrow is condensed "Arial" there, keeps the family name a
    /// drawing knows it by (name 1): a style naming its file, or that name,
    /// draws in that face, not in the wider family's regular one.
    #[test]
    fn a_condensed_face_resolves_by_its_own_family_name() {
        let _one = one_at_a_time();
        let bytes = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../web/fonts/latin.ttf"))
            .expect("bundled web font");
        let narrow = condensed_face(&bytes, "Ocsfoldtest Narrow", "Ocsfoldtest");
        register_font_file("OCSFOLDN-Test.ttf", &narrow).expect("a face");

        assert_eq!(
            family_for_reference("ocsfoldn-test.TTF").as_deref(),
            Some("Ocsfoldtest Narrow"),
            "the style's file names the condensed face"
        );
        assert_eq!(
            family_for_reference("Ocsfoldtest Narrow").as_deref(),
            Some("Ocsfoldtest Narrow")
        );
    }

    /// A DWG stores a style's TrueType font as a file name, so every installed
    /// face has to be reachable by the name of its file — case-insensitively,
    /// and whether it comes as a bare name or as a path.
    #[test]
    fn face_files_resolve_to_their_family() {
        let _one = one_at_a_time();
        // As the app does: another test in this binary poisons the lock on
        // purpose while it runs.
        let found = fonts()
            .db
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .faces()
            .find_map(|face| match &face.source {
                fontdb::Source::File(path) => {
                    let file = path.file_name()?.to_string_lossy().into_owned();
                    let family = face.families.first().map(|(name, _)| name.clone())?;
                    Some((file, family))
                }
                _ => None,
            });
        let Some((file, family)) = found else {
            eprintln!("no installed face files on this host; skipping");
            return;
        };
        // A bold / italic file names that face of the family.
        let family_of = |name: &str| family_for_file(name).map(|f| split_style(&f).0.to_string());
        let family_of_reference =
            |name: &str| family_for_reference(name).map(|f| split_style(&f).0.to_string());

        assert_eq!(family_of(&file).as_deref(), Some(family.as_str()));
        assert_eq!(
            family_of(&file.to_ascii_uppercase()).as_deref(),
            Some(family.as_str())
        );
        assert_eq!(
            family_of_reference(&format!("/somewhere/else/{file}")).as_deref(),
            Some(family.as_str())
        );
        assert_eq!(family_for_file("no-such-face-9f3.ttf"), None);
        assert_eq!(family_for_reference("   "), None);
    }

    /// `arialbd.ttf` on a machine without it takes the bold face of the family
    /// that stands in, not its regular one.
    #[test]
    fn a_bold_or_italic_file_keeps_its_style_in_a_stand_in_family() {
        for (file, style) in [
            ("arial.ttf", (false, false)),
            ("arialbd.ttf", (true, false)),
            ("ARIALI.TTF", (false, true)),
            ("C:\\Windows\\Fonts\\timesbi.ttf", (true, true)),
            ("couri.ttf", (false, true)),
            ("romans.shx", (false, false)),
        ] {
            assert_eq!(file_style(&file.to_lowercase()), style, "{file}");
            if family_for_file(file).is_some() || style == (false, false) {
                continue;
            }
            // As far as the family that stands in has the face.
            let Some(family) = canonical_family_name(file) else {
                continue;
            };
            let Some(styled) = styled_family(&family, style.0, style.1) else {
                continue;
            };
            assert_eq!(family_for_reference(file), Some(styled), "{file}");
        }
    }

    /// The bundled face with its family renamed (same length) and, when
    /// `east_asian`, a Japanese code page added to its OS/2 table.
    fn renamed_face(family: &[u8; 9], east_asian: bool) -> Vec<u8> {
        let mut bytes =
            std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../web/fonts/greek.ttf"))
                .expect("bundled web font");
        let table = |bytes: &[u8], tag: &[u8; 4]| {
            let count = u16::from_be_bytes([bytes[4], bytes[5]]) as usize;
            (0..count).map(|i| 12 + 16 * i).find(|&at| &bytes[at..at + 4] == tag).map(|at| {
                let word = |at: usize| u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap());
                (word(at + 8) as usize, word(at + 12) as usize)
            })
        };
        let (name, length) = table(&bytes, b"name").unwrap();
        let wide = |text: &[u8]| text.iter().flat_map(|&b| [0, b]).collect::<Vec<u8>>();
        for (from, to) in [
            (b"Noto Sans".to_vec(), family.to_vec()),
            (wide(b"Noto Sans"), wide(family)),
        ] {
            let mut at = name;
            while let Some(found) =
                bytes[at..name + length].windows(from.len()).position(|w| w == from)
            {
                at += found;
                bytes[at..at + to.len()].copy_from_slice(&to);
                at += to.len();
            }
        }
        if east_asian {
            let (os2, _) = table(&bytes, b"OS/2").unwrap();
            bytes[os2 + 79] |= 0x02; // bit 17 of ulCodePageRange1: JIS/Japan
        }
        bytes
    }

    /// `@Family` names the vertical-writing use of a face that covers an East
    /// Asian code page: text set in it uses that face. Any other face has no
    /// such name.
    #[test]
    fn at_prefix_names_only_an_east_asian_face() {
        let _one = one_at_a_time();
        let (vertical, _) = register_font_file(
            "C:\\Fonts\\AtPrefixVert-Test.ttf",
            &renamed_face(b"Vertxtest", true),
        )
        .expect("a face");
        assert_eq!(vertical, "Vertxtest");
        assert_eq!(family_for_reference("@Vertxtest").as_deref(), Some("Vertxtest"));
        assert_eq!(family_for_reference(" @Vertxtest ").as_deref(), Some("Vertxtest"));

        let (latin, _) = register_font_file(
            "C:\\Fonts\\AtPrefixLatin-Test.ttf",
            &renamed_face(b"Latnxtest", false),
        )
        .expect("a face");
        assert_eq!(latin, "Latnxtest");
        assert_eq!(family_for_reference("Latnxtest").as_deref(), Some("Latnxtest"));
        assert_eq!(family_for_reference("@Latnxtest"), None);
        assert_eq!(family_for_reference("@"), None);
    }

    #[test]
    fn sans_aliases_map_to_noto_sans() {
        let _one = one_at_a_time();
        for name in [
            "Arial",
            "Helvetica",
            "Verdana",
            "Tahoma",
            "Calibri",
            "Segoe UI",
            "Liberation Sans",
            "DejaVu Sans",
        ] {
            assert_eq!(
                alias_targets(&name.to_lowercase()),
                Some(&["Noto Sans"][..]),
                "{name} must alias to Noto Sans"
            );
        }
    }

    #[test]
    fn serif_aliases_prefer_serif_with_sans_fallback() {
        let _one = one_at_a_time();
        for name in [
            "Cambria",
            "Times New Roman",
            "Georgia",
            "Liberation Serif",
            "DejaVu Serif",
        ] {
            assert_eq!(
                alias_targets(&name.to_lowercase()),
                Some(&["Noto Serif", "Noto Sans"][..]),
                "{name} must alias to Noto Serif first, Noto Sans second"
            );
        }
    }

    #[test]
    fn alias_resolution_is_case_insensitive_and_needs_a_target() {
        let _one = one_at_a_time();
        // Only the sans stand-in available (today's web fetch set): a serif
        // alias degrades to Noto Sans rather than resolving to nothing.
        assert_eq!(
            alias_resolution("arial", |f| f == "Noto Sans"),
            Some("Noto Sans")
        );
        assert_eq!(
            alias_resolution("ARIAL", |f| f == "Noto Sans"),
            Some("Noto Sans")
        );
        assert_eq!(
            alias_resolution("cambria", |f| f == "Noto Sans"),
            Some("Noto Sans")
        );
        // Serif preferred when a serif subset is present.
        assert_eq!(
            alias_resolution("cambria", |f| f == "Noto Serif"),
            Some("Noto Serif")
        );
        // Nothing registered yet — fetch still in flight.
        assert_eq!(alias_resolution("arial", |_| false), None);
        // Unknown / stroke-font names are never aliased.
        assert_eq!(alias_resolution("txt", |_| true), None);
        assert_eq!(alias_resolution("isocp", |_| true), None);
        assert_eq!(alias_resolution("monospace", |_| true), None);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn transmittal_font_dirs_register_exact_truetype_files() {
        let _one = one_at_a_time();
        let bytes = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../web/fonts/greek.ttf"))
            .expect("bundled web font");
        for (tag, nested, structured) in [
            ("root", false, true),
            ("xref", true, true),
            ("flat", false, false),
        ] {
            let dir = std::env::temp_dir().join(format!(
                "ocs-sysfont-transmittal-{tag}-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            let fonts = if structured {
                dir.join("Fonts")
            } else {
                dir.clone()
            };
            let base = if nested {
                dir.join("xref/discipline")
            } else {
                dir.clone()
            };
            std::fs::create_dir_all(&fonts).unwrap();
            std::fs::create_dir_all(&base).unwrap();
            let file = format!("Packaged-{tag}-{}.ttf", std::process::id());
            std::fs::write(fonts.join(&file), &bytes).unwrap();

            load_drawing_fonts(Some(&base), &document::Document::new());

            let (_, packaged) = transmittal_face(&file, false, false)
                .unwrap_or_else(|| panic!("{file} was not registered from {}", fonts.display()));
            assert_eq!(packaged, bytes);
            std::fs::remove_dir_all(dir).unwrap();
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn preserved_relative_fonts_resolve_by_owning_drawing() {
        let _one = one_at_a_time();
        let dir = std::env::temp_dir().join(format!(
            "ocs-sysfont-preserved-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        for (folder, source) in [("first", "greek.ttf"), ("second", "latin.ttf")] {
            let base = dir.join(folder);
            std::fs::create_dir_all(base.join("assets")).unwrap();
            std::fs::write(
                base.join("assets/shared.ttf"),
                std::fs::read(
                    concat!(env!("CARGO_MANIFEST_DIR"), "/../../web/fonts/").to_owned() + source,
                )
                .unwrap(),
            )
            .unwrap();
            let mut doc = document::Document::new();
            let mut style = document::tables::TextStyle::new("Preserved");
            style.font_file = "assets/shared.ttf".into();
            doc.text_styles.add(style).unwrap();
            load_drawing_fonts(Some(&base), &doc);
        }

        let mut ids = Vec::new();
        for folder in ["first", "second"] {
            let base = dir.join(folder);
            let path = std::fs::canonicalize(base.join("assets/shared.ttf")).unwrap();
            let expected = fonts()
                .by_path
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(&path)
                .cloned()
                .unwrap();
            assert_eq!(
                family_for_reference_at("assets/shared.ttf", Some(&base)),
                Some(expected.family)
            );
            ids.push(expected.id);
        }
        assert_ne!(ids[0], ids[1]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn picker_aliases_only_once_noto_arrives() {
        let _one = one_at_a_time();
        // Before any fetch lands the picker must not offer unresolvable names.
        let mut empty: Vec<String> = Vec::new();
        merge_web_aliases(&mut empty);
        assert!(empty.is_empty());

        // With the Noto set present the aliases join, sorted and de-duplicated.
        let mut with_noto = vec!["Noto Sans CJK SC".to_string(), "Noto Sans".to_string()];
        merge_web_aliases(&mut with_noto);
        assert_eq!(
            with_noto,
            vec![
                "Arial".to_string(),
                "Book Antiqua".to_string(),
                "Calibri".to_string(),
                "Cambria".to_string(),
                "Constantia".to_string(),
                "DejaVu Sans".to_string(),
                "DejaVu Serif".to_string(),
                "Garamond".to_string(),
                "Georgia".to_string(),
                "Helvetica".to_string(),
                "Liberation Sans".to_string(),
                "Liberation Serif".to_string(),
                "Noto Sans".to_string(),
                "Noto Sans CJK SC".to_string(),
                "Palatino Linotype".to_string(),
                "Segoe UI".to_string(),
                "Tahoma".to_string(),
                "Times New Roman".to_string(),
                "Verdana".to_string(),
            ]
        );

        // A registry that already carries an alias name (case differs) dedupes.
        let mut dup = vec!["noto sans".to_string()];
        merge_web_aliases(&mut dup);
        assert_eq!(
            dup.iter()
                .filter(|f| f.eq_ignore_ascii_case("Noto Sans"))
                .count(),
            1
        );
    }

    /// Font files are parsed while the font database is locked
    /// (`with_face_data` runs its closure inside the lock). A panic there, on
    /// a damaged font, is caught by the open or export that read it, but it
    /// leaves the lock poisoned, and every later text draw used to panic on
    /// the UI thread when it took the lock. The caches and the database stay
    /// usable after a panic, so the next lock must recover them.
    #[test]
    fn a_panic_while_a_font_is_parsed_does_not_break_later_text() {
        let _one = one_at_a_time();
        let bytes = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../web/fonts/greek.ttf"))
            .expect("bundled web font");
        let (family, _) = register_font_file("Poison-Test.ttf", &bytes).expect("a face");
        // The bundled subsets all call their family "Noto Sans", and the
        // database is shared with every test in this binary: once another
        // test has registered the Latin subset, the family resolves to that
        // face, which has no Greek. Ask for signs every subset carries.
        // Two tests delete the files of the faces they load, so the family
        // can also resolve to a face that draws nothing: the panic is raised
        // in this test's own face, and the draws after it are compared with
        // a draw before it.
        let section = crate::text::ttf_glyph::glyph(&family, '\u{a7}');
        let id = file_face("Poison-Test.ttf")
            .expect("the registered face")
            .id;

        let caught = std::panic::catch_unwind(|| {
            fonts()
                .db
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .with_face_data::<_, ()>(id, |_, _| panic!("a damaged font"))
        });
        assert!(caught.is_err());
        assert!(
            fonts().db.is_poisoned(),
            "the panic poisoned the font database"
        );

        // What a text draw does next: find the face, read it, build a glyph.
        assert!(has_family(&family));
        let _ = with_face_data(&family, |data, _| data.len());
        let plus = crate::text::ttf_glyph::glyph(&family, '\u{b1}');
        assert_eq!(
            plus.is_some(),
            section.is_some(),
            "text draws as before the panic"
        );

        // The lock is shared with every other test in this binary.
        fonts().db.clear_poison();
    }

    #[test]
    fn desktop_metric_twins_resolve_common_windows_and_legacy_turkish_names() {
        let _one = one_at_a_time();
        let linux_set = [
            "Liberation Sans",
            "Liberation Sans Narrow",
            "Liberation Serif",
            "Liberation Mono",
            "DejaVu Sans",
            "Noto Sans",
        ];
        let has_linux = |name: &str| linux_set.iter().any(|f| f.eq_ignore_ascii_case(name));

        // Exact installed family always wins when present.
        assert_eq!(
            desktop_twin_resolution("arial", |name| name == "Arial" || has_linux(name)),
            Some("Arial")
        );

        // Without Microsoft proprietary fonts, Linux resolves to metric twins.
        for req in [
            "arial",
            "arial.ttf",
            "C:\\Windows\\Fonts\\ARIAL.TTF",
            "Arial Tur",
            "arialbd.ttf",
        ] {
            assert_eq!(
                desktop_twin_resolution(&req.to_lowercase(), has_linux),
                Some("Liberation Sans"),
                "unexpected twin for {req}"
            );
        }
        assert_eq!(
            desktop_twin_resolution("arialn", has_linux),
            Some("Liberation Sans Narrow")
        );
        for req in ["times new roman", "times new roman tur", "times.ttf"] {
            assert_eq!(
                desktop_twin_resolution(req, has_linux),
                Some("Liberation Serif"),
                "unexpected twin for {req}"
            );
        }
        assert_eq!(
            desktop_twin_resolution("courier new", has_linux),
            Some("Liberation Mono")
        );
        // Degrades cleanly when Liberation is absent.
        assert_eq!(
            desktop_twin_resolution("arial", |f| f == "DejaVu Sans"),
            Some("DejaVu Sans")
        );

        // Unknown names and .shx files never match TrueType metric twins.
        assert_eq!(desktop_twin_resolution("no such family", has_linux), None);
        assert_eq!(desktop_twin_resolution("txt.shx", has_linux), None);
        assert_eq!(desktop_twin_resolution("isocp.shx", has_linux), None);
        assert_eq!(desktop_twin_resolution("romans.shx", has_linux), None);

        // ETRANSMIT must never package a metric-twin stand-in as the original
        // proprietary font when the exact family is missing.
        if !families().iter().any(|f| f.eq_ignore_ascii_case("Arial Tur")) {
            assert!(transmittal_face("Arial Tur", false, false).is_none());
        }
    }

    /// Text height is the height of the capital A, which the free fonts do not
    /// copy along with the widths: only a stand-in that copies the widths takes
    /// the height of the font it stands for.
    #[test]
    fn a_stand_in_with_the_same_widths_names_its_original() {
        assert_eq!(Original::with_twin("arial", "Liberation Sans"), Some(Original::Arial));
        assert_eq!(Original::with_twin("arialbd", "Arimo"), Some(Original::Arial));
        assert_eq!(
            Original::with_twin("times", "Liberation Serif"),
            Some(Original::TimesNewRoman)
        );
        assert_eq!(Original::with_twin("calibri", "Carlito"), Some(Original::Calibri));
        // The font itself, and fonts with widths of their own.
        assert_eq!(Original::with_twin("arial", "Arial"), None);
        assert_eq!(Original::with_twin("arial", "DejaVu Sans"), None);
        assert_eq!(Original::with_twin("calibri", "Liberation Sans"), None);
        assert_eq!(Original::with_twin("segoe ui", "Liberation Sans"), None);
        assert_eq!(Original::with_twin("no such family", "Arimo"), None);

        for name in ["Arimo", "Arimo\u{2}A", "Arimo\u{2}Abi", "Arimo\u{2}i"] {
            assert_eq!(FaceName::parse(name).to_string(), name);
        }
        assert_eq!(split_style("Arimo\u{2}A"), ("Arimo", false, false));
        assert_eq!(split_style("Arimo\u{2}Tb"), ("Arimo", true, false));
    }

    #[test]
    fn a_missing_font_file_keeps_its_face_and_its_original() {
        let _one = one_at_a_time();
        let installed = |name: &str| families().iter().any(|f| f.eq_ignore_ascii_case(name));
        if installed("Arial") || !installed("Liberation Sans") {
            eprintln!("needs Liberation Sans in the place of Arial; skipping");
            return;
        }
        for name in ["Arial", "arial.ttf", "Arial Tur"] {
            let drawn = canonical_family_name(name).unwrap();
            assert_eq!(split_style(&drawn), ("Liberation Sans", false, false), "{name}");
            assert_eq!(stands_for(&drawn), Some(Original::Arial), "{name}");
            // A resolved name resolves to itself.
            assert_eq!(canonical_family_name(&drawn).as_ref(), Some(&drawn));
        }
        let own = canonical_family_name("Liberation Sans").unwrap();
        assert_eq!(stands_for(&own), None);

        if styled_family("Liberation Sans", true, true).is_none() {
            return;
        }
        for (file, bold, italic) in [
            ("arialbd.ttf", true, false),
            ("ariali.ttf", false, true),
            ("arialbi.ttf", true, true),
        ] {
            let drawn = canonical_family_name(file).unwrap();
            assert_eq!(split_style(&drawn), ("Liberation Sans", bold, italic), "{file}");
            assert_eq!(stands_for(&drawn), Some(Original::Arial), "{file}");
        }
        let bold = styled_family("Arial", true, false).unwrap();
        assert_eq!(stands_for(&bold), Some(Original::Arial));
        assert_eq!(split_style(&bold), ("Liberation Sans", true, false));
    }
}
