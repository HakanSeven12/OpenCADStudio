//! Host-side glue for dynamic text field evaluation.
//!
//! The field language (DIESEL + AcVar), the field structure/linkage, and all
//! date math live in the reader library ([`document::fields`]). OCS only
//! supplies the **environment** — the current clock, OS login and environment
//! variables — through [`FieldContext`]. A DWG library must stay deterministic
//! and platform-neutral, so the one genuinely system-specific bit (reading the
//! clock / OS user) lives here in the app instead.

use document::fields::FieldContext;
use document::types::Handle;
use document::Document;

/// OCS's environment provider for field evaluation. With the document at
/// hand it also answers the system variables the engine asks the host for.
struct OcsFieldContext<'a>(Option<&'a Document>);

impl FieldContext for OcsFieldContext<'_> {
    fn now_julian(&self) -> f64 {
        // Fields show local time. Unix epoch is Julian Day 2440587.5.
        now_utc_julian() + utc_offset_days()
    }

    fn file_times(&self) -> Option<(f64, f64)> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let meta = std::fs::metadata(self.0?.source_path.as_deref()?).ok()?;
            let julian = |t: std::time::SystemTime| -> Option<f64> {
                let secs = t.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs_f64();
                Some(secs / 86_400.0 + 2_440_587.5 + utc_offset_days())
            };
            Some((
                julian(meta.created().ok()?)?,
                julian(meta.modified().ok()?)?,
            ))
        }
        #[cfg(target_arch = "wasm32")]
        None
    }

    fn login(&self) -> Option<String> {
        // The account's display name, as the reference shows it.
        if let Some(name) = display_name() {
            return Some(name);
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            for var in ["USER", "LOGNAME", "USERNAME"] {
                if let Ok(v) = std::env::var(var) {
                    if !v.is_empty() {
                        return Some(v);
                    }
                }
            }
        }
        None
    }

    fn getvar(&self, name: &str) -> Option<String> {
        self.0.and_then(|document| sysvar(document, name))
    }

    fn file_size(&self) -> Option<u64> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let path = self.0?.source_path.as_deref()?;
            std::fs::metadata(path).ok().map(|m| m.len())
        }
        #[cfg(target_arch = "wasm32")]
        None
    }

    fn date_locale(&self) -> document::fields::DateLocale {
        os_date_locale()
    }

    fn sheet_sets(
        &self,
        f: &mut dyn FnMut(&document::sheet_set::SheetSetDatabase) -> Option<String>,
    ) -> Option<String> {
        let sets = SHEET_SETS.read().ok()?;
        sets.iter().find_map(f)
    }

    fn getenv(&self, name: &str) -> Option<String> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            std::env::var(name).ok().filter(|v| !v.is_empty())
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = name;
            None
        }
    }
}

/// The sheet sets open in the Sheet Set Manager, for `\AcSm` fields. The
/// manager replaces the list whenever a set opens, closes or changes.
static SHEET_SETS: std::sync::RwLock<Vec<document::sheet_set::SheetSetDatabase>> =
    std::sync::RwLock::new(Vec::new());

pub fn set_sheet_sets(sets: Vec<document::sheet_set::SheetSetDatabase>) {
    if let Ok(mut guard) = SHEET_SETS.write() {
        *guard = sets;
    }
}

/// Tests that open sheet sets take this first: the open sets are one list
/// for the whole process, so two such tests at the same time would see each
/// other's sets.
#[cfg(any(test, feature = "test-hooks"))]
pub fn sheet_sets_one_at_a_time() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// Re-evaluate the field hosted by entity `host` (usually an MTEXT), or `None`
/// to keep the cached text. Thin wrapper over the library engine.
pub fn resolve(document: &Document, host: Handle) -> Option<String> {
    document::fields::resolve(document, host, &OcsFieldContext(Some(document)))
}

/// FIELDEVAL of the drawing (kept in its variable dictionary; default 31):
/// the events that update fields — 1 open, 2 save, 4 plot, 8 eTransmit,
/// 16 regen.
pub fn fieldeval(document: &Document) -> i32 {
    document
        .drawing_variable("FIELDEVAL")
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(31)
}

/// Update the fields an event evaluates and store their values in the host
/// texts: `event` 1 open, 2 save or 16 regen (masked with FIELDEVAL), or 32
/// an explicit UPDATEFIELD. `hosts` limits it to those hosts. Returns the
/// hosts whose text changed and the number of fields the hosts hold.
pub fn update_fields(
    document: &mut Document,
    event: i32,
    hosts: Option<&[Handle]>,
) -> (Vec<Handle>, usize) {
    let event = if event == 32 {
        event
    } else {
        event & fieldeval(document)
    };
    if event == 0 || document.fields.is_empty() {
        return (Vec::new(), 0);
    }
    let snapshot = document.clone();
    let context = OcsFieldContext(Some(&snapshot));
    if let (32, Some(hosts)) = (event, hosts) {
        let (mut tables, text_hosts): (Vec<_>, Vec<_>) =
            hosts.iter().copied().partition(|handle| {
                matches!(
                    snapshot.get_entity(*handle),
                    Some(document::EntityType::Table(_))
                )
            });
        tables.sort_unstable();
        tables.dedup();
        let (mut changed, mut found) = document.update_fields(&context, event, Some(&text_hosts));
        for table in tables {
            let (updated, count) = document.update_table_cell_fields(&context, table);
            found += count;
            if updated {
                changed.push(table);
            }
        }
        return (changed, found);
    }
    document.update_fields(&context, event, hosts)
}

/// Evaluate the fields of a reference's drawing the way its host shows them:
/// the variables they read (DWGNAME, DWGPREFIX, custom properties, …) are the
/// host's, not the referenced file's. Runs as the host's open event.
pub fn update_xref_fields(xref: &mut Document, host: &Document) -> Vec<Handle> {
    if xref.fields.is_empty() || fieldeval(host) & 1 == 0 {
        return Vec::new();
    }
    xref.update_fields(&OcsFieldContext(Some(host)), 1, None).0
}

/// Recompute a table's cell formulas into its block after the table changed;
/// returns the cell texts that changed.
pub fn refresh_table_formulas(document: &mut Document, table: Handle) -> Vec<Handle> {
    // Copying the drawing is only worth it for a table with a field.
    let has_field = matches!(
        document.get_entity(table),
        Some(document::EntityType::Table(t)) if t
            .rows
            .iter()
            .flat_map(|row| &row.cells)
            .flat_map(|cell| &cell.contents)
            .any(|content| content.field_handle.is_some())
    );
    if !has_field {
        return Vec::new();
    }
    let snapshot = document.clone();
    document.refresh_table_formulas(&OcsFieldContext(Some(&snapshot)), table)
}

/// The text a table cell shows for its field: a formula is evaluated live
/// (it reads other cells), any other field shows its stored value.
pub fn cell_text(document: &Document, field: Handle, table: Handle) -> Option<String> {
    document::fields::cell_field_text(document, field, table, &OcsFieldContext(Some(document)))
}

/// Evaluate one field code (`\AcVar Date \f "yyyy-MM-dd"`, or the `%<…>%`
/// form) for a preview; `None` when it cannot be evaluated.
pub fn evaluate(
    document: &Document,
    code: &str,
    objects: &[Handle],
    host: Option<Handle>,
) -> Option<String> {
    document::fields::evaluate_code(
        document,
        code,
        objects,
        host,
        &OcsFieldContext(Some(document)),
    )
}

/// The system variables the Field dialog lists, in its order (lower case).
pub const SYSVARS: &[&str] = &[
    "aunits",
    "auprec",
    "celtscale",
    "chamfera",
    "chamferb",
    "chamferc",
    "chamferd",
    "clayer",
    "dimscale",
    "dimtxt",
    "dwgname",
    "dwgprefix",
    "elevation",
    "filletrad",
    "insbase",
    "insunits",
    "limmax",
    "limmin",
    "ltscale",
    "lunits",
    "luprec",
    "measurement",
    "mirrtext",
    "pdmode",
    "pdsize",
    "textsize",
    "textstyle",
    "thickness",
    "useri1",
    "useri2",
    "useri3",
    "useri4",
    "useri5",
    "userr1",
    "userr2",
    "userr3",
    "userr4",
    "userr5",
];

/// Real system variables show six decimals, as the reference shows them
/// (TEXTSIZE 2.500000).
fn num(v: f64) -> String {
    format!("{v:.6}")
}

/// The property a `CustomDP.<Name>` field variable names (the stored code
/// for a custom drawing property).
pub fn custom_property_name(variable: &str) -> Option<&str> {
    let variable = variable.trim();
    let prefix = variable.get(..CUSTOM_PROPERTY_PREFIX.len())?;
    prefix
        .eq_ignore_ascii_case(CUSTOM_PROPERTY_PREFIX)
        .then(|| variable[CUSTOM_PROPERTY_PREFIX.len()..].trim())
}

/// The variable prefix of a custom drawing property in a field code.
pub const CUSTOM_PROPERTY_PREFIX: &str = "CustomDP.";

/// The field code that shows custom drawing property `name`.
pub fn custom_property_code(name: &str) -> String {
    format!("\\AcVar {CUSTOM_PROPERTY_PREFIX}{name}")
}

/// A system variable's value as a field shows it.
pub fn sysvar(document: &Document, name: &str) -> Option<String> {
    let h = &document.header;
    let path = document.source_path.as_deref().unwrap_or("");
    let (folder, file) = match path.rfind(['/', '\\']) {
        Some(i) => (&path[..=i], &path[i + 1..]),
        None => ("", path),
    };
    Some(match name.trim().to_ascii_lowercase().as_str() {
        "aunits" => h.angular_unit_format.to_string(),
        "auprec" => h.angular_unit_precision.to_string(),
        "celtscale" => num(h.current_entity_linetype_scale),
        "chamfera" => num(h.chamfer_distance_a),
        "chamferb" => num(h.chamfer_distance_b),
        "chamferc" => num(h.chamfer_length),
        "chamferd" => num(h.chamfer_angle),
        "clayer" => h.current_layer_name.clone(),
        "dimscale" => num(h.dim_scale),
        "dimtxt" => num(h.dim_text_height),
        "dwgname" => {
            if file.is_empty() {
                "Drawing1.dwg".to_string()
            } else {
                file.to_string()
            }
        }
        "dwgprefix" => folder.to_string(),
        "elevation" => num(h.elevation),
        "filletrad" => num(h.fillet_radius),
        "insbase" => {
            let p = h.model_space_insertion_base;
            format!("{},{},{}", num(p.x), num(p.y), num(p.z))
        }
        "insunits" => h.insertion_units.to_string(),
        "limmax" => format!(
            "{},{}",
            num(h.model_space_limits_max.x),
            num(h.model_space_limits_max.y)
        ),
        "limmin" => format!(
            "{},{}",
            num(h.model_space_limits_min.x),
            num(h.model_space_limits_min.y)
        ),
        "ltscale" => num(h.linetype_scale),
        "lunits" => h.linear_unit_format.to_string(),
        "luprec" => h.linear_unit_precision.to_string(),
        "measurement" => h.measurement.to_string(),
        "mirrtext" => i16::from(h.mirror_text).to_string(),
        "pdmode" => h.point_display_mode.to_string(),
        "pdsize" => num(h.point_display_size),
        "textsize" => num(h.text_height),
        "textstyle" => h.current_text_style_name.clone(),
        "thickness" => num(h.thickness),
        "useri1" => h.user_int1.to_string(),
        "useri2" => h.user_int2.to_string(),
        "useri3" => h.user_int3.to_string(),
        "useri4" => h.user_int4.to_string(),
        "useri5" => h.user_int5.to_string(),
        "userr1" => num(h.user_real1),
        "userr2" => num(h.user_real2),
        "userr3" => num(h.user_real3),
        "userr4" => num(h.user_real4),
        "userr5" => num(h.user_real5),
        _ => return None,
    })
}

/// Seconds since the Unix epoch. Native uses the system clock; wasm uses the JS
/// `Date` clock. This platform-specific read stays in the app, not the library.
fn epoch_secs() -> i64 {
    #[cfg(not(target_arch = "wasm32"))]
    {
        use std::time::{SystemTime, UNIX_EPOCH};
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0)
    }
    #[cfg(target_arch = "wasm32")]
    {
        (js_sys::Date::now() / 1000.0) as i64
    }
}

/// The `_text` container field of `host` (its handle and template code),
/// a few dictionaries below the host.
fn text_container(document: &Document, host: Handle) -> Option<(Handle, &str)> {
    let owner = |handle: Handle| -> Option<Handle> {
        if let Some(field) = document.fields.get(&handle) {
            return Some(field.owner);
        }
        match document.objects.get(&handle)? {
            document::objects::ObjectType::Dictionary(dictionary) => Some(dictionary.owner),
            _ => None,
        }
    };
    // The text container sits a few dictionaries below its host.
    let hosted_by = |mut handle: Handle| {
        for _ in 0..12 {
            match owner(handle) {
                Some(next) if next == host => return true,
                Some(next) => handle = next,
                None => return false,
            }
        }
        false
    };
    document
        .fields
        .values()
        .find(|field| field.evaluator == "_text" && hosted_by(field.handle))
        .map(|field| (field.handle, field.code.as_str()))
}

/// The one field a text is made of, as FIELD inserts it: the field's code
/// and the objects it reads. `None` when the text has no field, or text
/// around or between its fields.
pub fn whole_text_field(document: &Document, host: Handle) -> Option<(String, Vec<Handle>)> {
    let (container, code) = text_container(document, host)?;
    if code.trim() != "%<\\_FldIdx 0>%" {
        return None;
    }
    let mut children = document
        .fields
        .values()
        .filter(|field| field.owner == container);
    let child = children.next()?;
    if children.next().is_some() {
        return None;
    }
    // Operands the field holds as fields of their own come back written in
    // its code.
    document::fields::inline_code(document, child.handle)
        .or_else(|| Some((child.code.clone(), child.objects.clone())))
}

/// One field of a text: its code, the objects it reads and what it shows.
pub type TextField = (String, Vec<Handle>, String);

/// The fields a text is made of: its template, with `%<\_FldIdx n>%` where
/// field `n` goes, and the fields in `n` order. `None` when it has none.
pub fn text_fields(document: &Document, host: Handle) -> Option<(String, Vec<TextField>)> {
    let (container, template) = text_container(document, host)?;
    let mut children: Vec<_> = document
        .fields
        .values()
        .filter(|field| field.owner == container)
        .collect();
    children.sort_by_key(|field| field.handle.value());
    let fields = children
        .into_iter()
        .map(|child| {
            let (code, objects) = document::fields::inline_code(document, child.handle)
                .unwrap_or_else(|| (child.code.clone(), child.objects.clone()));
            let shown = match document.objects.get(&child.handle) {
                Some(document::objects::ObjectType::Field(field)) if field.value.display().is_empty() => {
                    field.value_string.clone()
                }
                Some(document::objects::ObjectType::Field(field)) => field.value.display().to_string(),
                _ => String::new(),
            };
            (code, objects, shown)
        })
        .collect();
    Some((template.to_string(), fields))
}

/// A short name for the field `code`, for where its value cannot show yet
/// (#5025): `\AcVar Filename` gives `Filename`, a sheet set or object
/// property its last name (`CurrentSheetTitle`, `Area`), a custom drawing
/// property its own name.
pub fn field_name(code: &str) -> String {
    let code = code.trim();
    let body = code.split(" \\f ").next().unwrap_or(code).trim();
    let (evaluator, rest) = body.split_once(' ').unwrap_or((body, ""));
    let evaluator = evaluator.trim_start_matches('\\');
    let rest = rest.trim();
    if evaluator.starts_with("AcExpr") {
        return "Formula".to_string();
    }
    if evaluator.starts_with("AcDiesel") {
        return "DieselExpression".to_string();
    }
    if let Some(name) = custom_property_name(rest) {
        return name.to_string();
    }
    let tail = rest.rsplit_once(").").map_or(rest, |(_, tail)| tail);
    let word = tail.split_whitespace().next().unwrap_or(tail);
    match word.rsplit('.').next().filter(|name| !name.is_empty()) {
        Some(name) => name.to_string(),
        None => evaluator.split('.').next().unwrap_or(evaluator).to_string(),
    }
}

/// Attach `field` (its code and referenced objects) to `host`, showing
/// `value`; `None` removes the host's field.
pub fn set_text_field(
    document: &mut Document,
    host: Handle,
    field: Option<(String, Vec<Handle>)>,
    value: &str,
) {
    match field {
        Some((code, objects)) => {
            let mut child = document::fields::NewField::new(code, value);
            child.objects = objects;
            document.set_text_field(host, "%<\\_FldIdx 0>%", vec![child]);
        }
        None => {
            document.remove_text_field(host);
        }
    }
}

/// The regional currency symbol (the default a Currency table cell
/// format starts with); `$` where the system does not tell.
pub fn os_currency_symbol() -> String {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Globalization::GetLocaleInfoEx;
        let mut buffer = [0u16; 16];
        // LOCALE_SCURRENCY of the user's default locale.
        let len = unsafe {
            GetLocaleInfoEx(
                std::ptr::null(),
                0x14,
                buffer.as_mut_ptr(),
                buffer.len() as i32,
            )
        };
        if len > 1 {
            return String::from_utf16_lossy(&buffer[..len as usize - 1]);
        }
    }
    "$".to_string()
}

/// Month and day names and the regional date / time pictures, as date
/// fields show them: the operating system's regional settings.
pub fn os_date_locale() -> document::fields::DateLocale {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Globalization::GetLocaleInfoEx;
        let info = |kind: u32| -> Option<String> {
            let mut buffer = [0u16; 128];
            // A null locale name is the user's default locale.
            let len = unsafe {
                GetLocaleInfoEx(
                    std::ptr::null(),
                    kind,
                    buffer.as_mut_ptr(),
                    buffer.len() as i32,
                )
            };
            (len > 1).then(|| String::from_utf16_lossy(&buffer[..len as usize - 1]))
        };
        let mut locale = document::fields::DateLocale::default();
        for k in 0..12u32 {
            if let Some(v) = info(0x38 + k) {
                locale.months[k as usize] = v; // LOCALE_SMONTHNAME1..
            }
            if let Some(v) = info(0x44 + k) {
                locale.months_abbr[k as usize] = v; // LOCALE_SABBREVMONTHNAME1..
            }
        }
        // LOCALE_SDAYNAME1 is Monday; the codec lists Sunday first.
        for k in 0..7u32 {
            let slot = ((k + 1) % 7) as usize;
            if let Some(v) = info(0x2A + k) {
                locale.days[slot] = v;
            }
            if let Some(v) = info(0x31 + k) {
                locale.days_abbr[slot] = v;
            }
        }
        if let Some(v) = info(0x28) {
            locale.am = v; // LOCALE_S1159
        }
        if let Some(v) = info(0x29) {
            locale.pm = v; // LOCALE_S2359
        }
        if let Some(v) = info(0x1F) {
            locale.short_date = v; // LOCALE_SSHORTDATE
        }
        if let Some(v) = info(0x20) {
            locale.long_date = v; // LOCALE_SLONGDATE
        }
        if let Some(v) = info(0x1003) {
            locale.long_time = v; // LOCALE_STIMEFORMAT
        }
        locale
    }
    #[cfg(not(target_os = "windows"))]
    document::fields::DateLocale::default()
}

/// FIELDDISPLAY box extent around a line of field text, in text heights:
/// from a third of the height below the baseline to 1.19 heights above it
/// (the reference's box, measured at 2.5 and 10 unit text).
pub const BOX_BELOW: f64 = 0.345;
pub const BOX_ABOVE: f64 = 1.19;

/// The gray the reference draws behind a field.
pub const BACKGROUND: [f32; 4] = [203.0 / 255.0, 203.0 / 255.0, 203.0 / 255.0, 1.0];

/// Whether `entity` hosts a field: its extension dictionary has ACAD_FIELD.
pub fn hosts_field(document: &Document, entity: &document::entities::EntityType) -> bool {
    matches!(entity, document::EntityType::Table(table) if table
        .rows
        .iter()
        .flat_map(|row| &row.cells)
        .flat_map(|cell| &cell.contents)
        .any(|item| item.field_handle.is_some()))
        || common_hosts_field(document, entity.common())
}

/// [`hosts_field`] for an entity known only by its common data, such as an
/// attribute of a block reference.
pub fn common_hosts_field(document: &Document, common: &document::entities::EntityCommon) -> bool {
    let Some(xdict) = common.xdictionary_handle else {
        return false;
    };
    matches!(
        document.objects.get(&xdict),
        Some(document::objects::ObjectType::Dictionary(d)) if d.get("ACAD_FIELD").is_some()
    )
}

fn now_utc_julian() -> f64 {
    epoch_secs() as f64 / 86_400.0 + 2_440_587.5
}

/// Local time minus UTC, in days (the zone's current offset).
pub fn utc_offset_days() -> f64 {
    utc_offset_days_at(epoch_secs() as i64)
}

/// Local time minus UTC, in days, at `secs` seconds since 1970: the zone's
/// offset then (its daylight saving and historical rules), as the reference
/// shows a stored time.
pub fn utc_offset_days_at(secs: i64) -> f64 {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
        use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToFileTime, SystemTimeToTzSpecificLocalTime};
        // 100 ns ticks since 1601-01-01.
        let ticks = (secs + 11_644_473_600).max(0) as u64 * 10_000_000;
        let utc = FILETIME {
            dwLowDateTime: ticks as u32,
            dwHighDateTime: (ticks >> 32) as u32,
        };
        // SAFETY: each call only writes the structure it is given.
        unsafe {
            let (mut st, mut lst): (SYSTEMTIME, SYSTEMTIME) = (std::mem::zeroed(), std::mem::zeroed());
            let mut local: FILETIME = std::mem::zeroed();
            if FileTimeToSystemTime(&utc, &mut st) != 0 && SystemTimeToTzSpecificLocalTime(std::ptr::null(), &st, &mut lst) != 0 && SystemTimeToFileTime(&lst, &mut local) != 0 {
                let local = ((local.dwHighDateTime as u64) << 32) | local.dwLowDateTime as u64;
                return (local as i64 - ticks as i64) as f64 / 864_000_000_000.0;
            }
        }
        0.0
    }
    #[cfg(unix)]
    {
        let now = secs as libc::time_t;
        // SAFETY: `localtime_r` only writes the `tm` it is given.
        let mut tm: libc::tm = unsafe { std::mem::zeroed() };
        if !unsafe { libc::localtime_r(&now, &mut tm) }.is_null() {
            return tm.tm_gmtoff as f64 / 86_400.0;
        }
        0.0
    }
    #[cfg(not(any(unix, target_os = "windows")))]
    0.0
}

/// A DWG stores its header dates in universal time only; the local TDCREATE
/// and TDUPDATE come from the zone, as the reference derives them on load.
pub fn local_header_dates(document: &mut Document) {
    let h = &mut document.header;
    let offset = utc_offset_days();
    if h.universal_create_date_julian != 0.0
        && h.create_date_julian == h.universal_create_date_julian
    {
        h.create_date_julian = h.universal_create_date_julian + offset;
    }
    if h.universal_update_date_julian != 0.0
        && h.update_date_julian == h.universal_update_date_julian
    {
        h.update_date_julian = h.universal_update_date_julian + offset;
    }
}

/// Stamp the header's update date (and the creation date of a new drawing)
/// in local and universal time before a save.
pub fn stamp_save_dates(document: &mut Document) {
    let utc = now_utc_julian();
    let local = utc + utc_offset_days();
    let h = &mut document.header;
    if h.create_date_julian == 0.0 && h.universal_create_date_julian == 0.0 {
        h.create_date_julian = local;
        h.universal_create_date_julian = utc;
    }
    h.update_date_julian = local;
    h.universal_update_date_julian = utc;
}

/// The signed-in account's display name, when it has one.
fn display_name() -> Option<String> {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Security::Authentication::Identity::{GetUserNameExW, NameDisplay};
        let mut buffer = [0u16; 256];
        let mut len = buffer.len() as u32;
        if unsafe { GetUserNameExW(NameDisplay, buffer.as_mut_ptr(), &mut len) } && len > 0 {
            return Some(String::from_utf16_lossy(&buffer[..len as usize]))
                .filter(|n| !n.trim().is_empty());
        }
        None
    }
    #[cfg(not(target_os = "windows"))]
    None
}

/// Copy each attribute definition's field onto the matching attribute of a
/// new block reference (block placeholders resolve against the reference).
/// Returns the attributes that received a field.
pub fn attach_attribute_fields(document: &mut Document, insert: Handle) -> Vec<Handle> {
    let context = OcsFieldContext(None);
    document.attach_attribute_fields(insert, &context)
}

/// Store fresh values for the sheet set fields (after a sheet set changed)
/// and return the hosts whose text changed. A field no open sheet set
/// resolves (`####`: its set was closed or not found) keeps its stored value.
pub fn refresh_sheet_set_fields(document: &mut Document) -> Vec<Handle> {
    let context = OcsFieldContext(None);
    let unresolved: Vec<(Handle, String)> = document
        .fields
        .values()
        .filter(|f| f.evaluator.starts_with("AcSm"))
        .filter(|f| {
            let host = field_host(document, f.handle).unwrap_or(Handle::NULL);
            document::fields::resolve_handle(document, f.handle, host, &context)
                .is_none_or(|v| v == "####")
        })
        .map(|f| (f.handle, f.evaluator.clone()))
        .collect();
    // ponytail: the engine refreshes every sheet set field, so the unresolved
    // ones are hidden from it (evaluator cleared) for this one call; a
    // "skip unresolved" switch in the engine would replace this.
    for (h, _) in &unresolved {
        if let Some(f) = document.fields.get_mut(h) {
            f.evaluator.clear();
        }
    }
    let changed = document.refresh_sheet_set_fields(&context);
    for (h, evaluator) in unresolved {
        if let Some(f) = document.fields.get_mut(&h) {
            f.evaluator = evaluator;
        }
    }
    changed
}

/// The hosts holding an `\AcVar` field (document properties, system
/// variables, dates), each once: what a change to the drawing's summary
/// information can alter.
pub fn acvar_hosts(document: &Document) -> Vec<Handle> {
    let mut hosts: Vec<Handle> = document
        .fields
        .values()
        .filter(|f| f.evaluator.starts_with("AcVar"))
        .filter_map(|f| field_host(document, f.handle))
        .collect();
    hosts.sort_by_key(|h| h.value());
    hosts.dedup();
    hosts
}

/// The entity hosting field `field`: up its owner chain (fields, then the
/// field dictionary and extension dictionary) to the first non-object.
fn field_host(document: &Document, field: Handle) -> Option<Handle> {
    let owner = |h: Handle| -> Option<Handle> {
        if let Some(f) = document.fields.get(&h) {
            return Some(f.owner);
        }
        match document.objects.get(&h)? {
            document::objects::ObjectType::Dictionary(d) => Some(d.owner),
            document::objects::ObjectType::Unknown { owner, .. } => Some(*owner),
            _ => None,
        }
    };
    let mut h = field;
    for _ in 0..12 {
        let o = owner(h)?;
        if owner(o).is_none() {
            return Some(o);
        }
        h = o;
    }
    None
}

/// Now as the OS long date, two spaces and the 24-hour time
/// (`Monday, October 5, 2026  09:26:39`).
pub fn long_date_time_now() -> String {
    let locale = os_date_locale();
    let picture = format!("{}  HH:mm:ss", locale.long_date);
    let now = now_utc_julian() + utc_offset_days();
    document::fields::format_dt_in(document::fields::julian_parts(now), &picture, &locale)
}

/// [`attach_attribute_fields`] with every field code passed through `map`.
pub fn attach_attribute_fields_mapped(
    document: &mut Document,
    insert: Handle,
    map: &dyn Fn(&str) -> String,
) -> Vec<Handle> {
    let context = OcsFieldContext(None);
    document.attach_attribute_fields_mapped(insert, &context, map)
}

/// Whether any attribute definition of `block` hosts a field.
pub fn block_has_attribute_fields(document: &Document, block: &str) -> bool {
    let Some(record) = document
        .block_records
        .iter()
        .find(|r| r.name.eq_ignore_ascii_case(block))
    else {
        return false;
    };
    record
        .entity_handles
        .iter()
        .filter_map(|h| document.get_entity(*h))
        .any(|e| {
            matches!(e, document::entities::EntityType::AttributeDefinition(_))
                && hosts_field(document, e)
        })
}

/// Give plot-time fields (PlotDate) the plot's time; returns the hosts whose
/// text changed.
pub fn stamp_plot_fields(document: &mut Document) -> Vec<Handle> {
    // The context reads a snapshot of the whole drawing; most drawings hold
    // no field, and a large one should not be copied for every plot.
    let has_fields = document
        .objects
        .values()
        .any(|object| matches!(object, document::objects::ObjectType::Field(_)));
    if !has_fields || fieldeval(document) & 4 == 0 {
        return Vec::new();
    }
    let snapshot = document.clone();
    let context = PlotContext(OcsFieldContext(Some(&snapshot)), None);
    document.stamp_plot_fields(&context)
}

/// Update the plot-time fields of one sheet as the sheet is plotted, as the
/// commercial application does: while a layout plots it is the current
/// layout, so a field reading `CTAB` (`%<\AcVar ctab>%`, a title block's
/// sheet number) shows that layout's name and not the tab that was open when
/// the plot started.
/// `block` is the layout's block record. Returns the hosts whose text changed.
pub fn stamp_layout_plot_fields(
    document: &mut Document,
    layout: &str,
    block: Handle,
) -> Vec<Handle> {
    // Only a field that reads CTAB depends on which sheet is plotting; skip
    // the snapshot below for every other drawing.
    let reads_ctab = document
        .fields
        .values()
        .any(|field| field.code.to_ascii_lowercase().contains("ctab"));
    if !reads_ctab || fieldeval(document) & 4 == 0 {
        return Vec::new();
    }
    // The sheet's own entities, the attributes of its inserts and, as the
    // commercial application evaluates them, the entities of every block
    // those inserts reach (a title block keeps its sheet number as text in
    // its definition).
    let mut hosts = Vec::new();
    let mut owners = vec![block];
    let mut seen = std::collections::HashSet::from([block]);
    while let Some(owner) = owners.pop() {
        for entity in document.entities() {
            if entity.common().owner_handle != owner {
                continue;
            }
            hosts.push(entity.common().handle);
            if let document::EntityType::Insert(insert) = entity {
                hosts.extend(insert.attributes.iter().map(|a| a.common.handle));
                if let Some(record) = document.block_records.get(&insert.block_name) {
                    if seen.insert(record.handle) {
                        owners.push(record.handle);
                    }
                }
            }
        }
    }
    if hosts.is_empty() {
        return Vec::new();
    }
    let snapshot = document.clone();
    let context = PlotContext(OcsFieldContext(Some(&snapshot)), Some(layout));
    document.update_fields(&context, 4, Some(&hosts)).0
}

/// The app context while a plot is produced; the layout, when given, is the
/// sheet being plotted and answers `CTAB`.
struct PlotContext<'a>(OcsFieldContext<'a>, Option<&'a str>);

impl FieldContext for PlotContext<'_> {
    fn now_julian(&self) -> f64 {
        self.0.now_julian()
    }
    fn file_times(&self) -> Option<(f64, f64)> {
        self.0.file_times()
    }
    fn plotting(&self) -> bool {
        true
    }
    fn login(&self) -> Option<String> {
        self.0.login()
    }
    fn getvar(&self, name: &str) -> Option<String> {
        match self.1 {
            Some(layout) if name.trim().eq_ignore_ascii_case("ctab") => Some(layout.to_string()),
            _ => self.0.getvar(name),
        }
    }
    fn file_size(&self) -> Option<u64> {
        self.0.file_size()
    }
    fn date_locale(&self) -> document::fields::DateLocale {
        self.0.date_locale()
    }
    fn getenv(&self, name: &str) -> Option<String> {
        self.0.getenv(name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use document::entities::{EntityType, MText};

    fn document_with_properties() -> Document {
        let mut document = Document::new();
        document.summary_info.custom_properties = vec![
            ("Client".into(), "Acme".into()),
            ("Job No".into(), "42-7".into()),
        ];
        document
    }

    fn shown(document: &Document, host: Handle) -> String {
        match document.get_entity(host) {
            Some(EntityType::MText(m)) => m.value.clone(),
            other => panic!("expected an MText, got {other:?}"),
        }
    }

    /// S6: the field code evaluates to the property's value, and the name
    /// matches without regard to case.
    #[test]
    fn a_custom_property_field_evaluates_to_the_value() {
        let document = document_with_properties();
        for code in [
            r"\AcVar CustomDP.Client",
            r"\AcVar CustomDP.client",
            r"\AcVar CustomDP.CLIENT",
            r"%<\AcVar CustomDP.Client>%",
        ] {
            assert_eq!(
                evaluate(&document, code, &[], None).as_deref(),
                Some("Acme"),
                "{code}"
            );
        }
        assert_eq!(
            evaluate(&document, r"\AcVar CustomDP.job no", &[], None).as_deref(),
            Some("42-7")
        );
    }

    /// S6: a property the drawing lacks is as unresolvable as any other
    /// unknown variable.
    #[test]
    fn a_missing_custom_property_is_unresolved_like_an_unknown_variable() {
        let document = document_with_properties();
        let unknown = evaluate(&document, r"\AcVar NoSuchVariable", &[], None);
        assert_eq!(
            evaluate(&document, r"\AcVar CustomDP.Missing", &[], None),
            unknown
        );
        let mut document = document;
        let host = document
            .add_entity(EntityType::MText(Box::new(MText::new())))
            .unwrap();
        set_text_field(
            &mut document,
            host,
            Some((r"\AcVar CustomDP.Missing".into(), vec![])),
            "old",
        );
        update_fields(&mut document, 32, None);
        let missing = shown(&document, host);
        set_text_field(
            &mut document,
            host,
            Some((r"\AcVar NoSuchVariable".into(), vec![])),
            "old",
        );
        update_fields(&mut document, 32, None);
        assert_eq!(missing, shown(&document, host));
    }

    fn layout_block(document: &Document, layout: Handle) -> Handle {
        match document.objects.get(&layout) {
            Some(document::objects::ObjectType::Layout(l)) => l.block_record,
            other => panic!("expected a layout, got {other:?}"),
        }
    }

    /// A title block's `%<\AcVar ctab>%` shows the sheet being plotted (as
    /// the commercial application plots it), not the tab that was open when the plot began; the
    /// fields of the other sheets are left alone.
    #[test]
    fn a_ctab_field_plots_as_the_name_of_its_sheet() {
        let mut document = Document::new();
        let sheet_06 = document.add_layout("06").unwrap();
        document.add_layout("07").unwrap();
        let block_06 = layout_block(&document, sheet_06);
        let mut hosts = Vec::new();
        for layout in ["06", "07"] {
            let host = document
                .add_entity_to_layout(EntityType::MText(Box::new(MText::new())), layout)
                .unwrap();
            set_text_field(
                &mut document,
                host,
                Some((r"\AcVar ctab".into(), vec![])),
                "Model",
            );
            hosts.push(host);
        }
        let changed = stamp_layout_plot_fields(&mut document, "06", block_06);
        assert_eq!(changed, vec![hosts[0]]);
        assert_eq!(shown(&document, hosts[0]), "06");
        assert_eq!(shown(&document, hosts[1]), "Model");
    }

    /// A title block that keeps the sheet number as text in its definition
    /// (not as an attribute) shows the plotting sheet too: the field is
    /// reached through the sheet's insert, and through a nested one.
    #[test]
    fn a_ctab_field_in_a_title_block_definition_plots_as_its_sheet() {
        use document::entities::{Insert, Text};
        use document::types::Vector3;
        let mut document = Document::new();
        let sheet_06 = document.add_layout("06").unwrap();
        let block_06 = layout_block(&document, sheet_06);
        crate::entities::doc_edit::define_block_raw_doc(
            &mut document,
            "STAMP",
            Vector3::new(0.0, 0.0, 0.0),
            &[EntityType::Text(Text::new())],
        );
        crate::entities::doc_edit::define_block_raw_doc(
            &mut document,
            "FRAME",
            Vector3::new(0.0, 0.0, 0.0),
            &[EntityType::Insert(Insert::new(
                "STAMP",
                Vector3::new(0.0, 0.0, 0.0),
            ))],
        );
        let text = document
            .entities_in_block("STAMP")
            .find_map(|entity| match entity {
                EntityType::Text(t) => Some(t.common.handle),
                _ => None,
            })
            .expect("title block text");
        set_text_field(
            &mut document,
            text,
            Some((r"\AcVar ctab".into(), vec![])),
            "Model",
        );
        document
            .add_entity_to_layout(
                EntityType::Insert(Insert::new("FRAME", Vector3::new(0.0, 0.0, 0.0))),
                "06",
            )
            .unwrap();

        let changed = stamp_layout_plot_fields(&mut document, "06", block_06);
        assert_eq!(changed, vec![text]);
        match document.get_entity(text) {
            Some(EntityType::Text(t)) => assert_eq!(t.value, "06"),
            other => panic!("expected the Text, got {other:?}"),
        }
    }

    /// Existing behavior: `\AcVar <Name>` keeps resolving summary fields.
    #[test]
    fn an_acvar_summary_field_still_evaluates() {
        let mut document = document_with_properties();
        document.summary_info.author = "Ana".into();
        assert_eq!(
            evaluate(&document, r"\AcVar Author", &[], None).as_deref(),
            Some("Ana")
        );
        // A bare custom property name keeps working as before.
        assert_eq!(
            evaluate(&document, r"\AcVar Client", &[], None).as_deref(),
            Some("Acme")
        );
    }
}
