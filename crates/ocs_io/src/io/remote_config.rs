// Remote switches read from Firebase Remote Config: commands turned off from
// afar and the oldest version still allowed to run.
//
// A build reads its Firebase web app from `OCS_FIREBASE_API_KEY`,
// `OCS_FIREBASE_PROJECT_ID` and `OCS_FIREBASE_APP_ID` at compile time; a
// build without them never asks and nothing is switched off. The project's
// Remote Config parameters:
//   disabled_commands  command names, separated by commas, spaces or lines
//                      (`LINE, EXTRUDE, BOX`): their buttons grey out and
//                      the commands refuse to start, wherever they come from.
//   min_version        versions older than this one must update to run.
//   update_message     the text of the required-update window (optional).
// The last answer is kept in the config folder, so the switches hold when
// the network is away.

use std::collections::HashSet;
use std::sync::RwLock;

/// What the remote configuration says.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RemoteConfig {
    /// Command names turned off, upper case.
    pub disabled_commands: HashSet<String>,
    /// Versions below this one have to update before they run.
    pub min_version: Option<String>,
    /// The required-update window's text, when the project sets one.
    pub update_message: Option<String>,
}

static CURRENT: RwLock<Option<RemoteConfig>> = RwLock::new(None);

fn set(config: RemoteConfig) {
    if let Ok(mut current) = CURRENT.write() {
        *current = Some(config);
    }
}

/// The configuration in force: the last fetched or kept one.
pub fn current() -> Option<RemoteConfig> {
    CURRENT.read().ok()?.clone()
}

/// The command name a command line starts with, as the switch list names it
/// (`_LINE`, `.line 0,0` and `-LAYER` read `LINE`, `LINE`, `LAYER`).
fn verb(command: &str) -> String {
    command
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .trim_start_matches(['\'', '_', '.', '-'])
        .to_ascii_uppercase()
}

/// Whether the command `command` starts was turned off remotely.
pub fn command_disabled(command: &str) -> bool {
    let verb = verb(command);
    !verb.is_empty()
        && CURRENT
            .read()
            .ok()
            .is_some_and(|current| current.as_ref().is_some_and(|c| c.disabled_commands.contains(&verb)))
}

/// The version this one must update to before it runs, if any.
pub fn required_version() -> Option<String> {
    let min = current()?.min_version?;
    super::update_check::is_newer(&min, ocs_base::APP_VERSION).then_some(min)
}

fn parse_entries(entries: &serde_json::Map<String, serde_json::Value>) -> RemoteConfig {
    let entry = |key: &str| {
        entries
            .get(key)
            .and_then(|value| value.as_str())
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
    };
    RemoteConfig {
        disabled_commands: entry("disabled_commands")
            .unwrap_or_default()
            .split(|c: char| c == ',' || c.is_whitespace())
            .map(verb)
            .filter(|name| !name.is_empty())
            .collect(),
        min_version: entry("min_version"),
        update_message: entry("update_message"),
    }
}

/// The Firebase web app this build asks, when it was built with one.
#[cfg(not(target_arch = "wasm32"))]
fn firebase() -> Option<(&'static str, &'static str, &'static str)> {
    Some((
        option_env!("OCS_FIREBASE_API_KEY").filter(|v| !v.is_empty())?,
        option_env!("OCS_FIREBASE_PROJECT_ID").filter(|v| !v.is_empty())?,
        option_env!("OCS_FIREBASE_APP_ID").filter(|v| !v.is_empty())?,
    ))
}

/// The kept answer and this install's Firebase identity.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Kept {
    config: Option<RemoteConfig>,
    fid: Option<String>,
    refresh_token: Option<String>,
}

#[cfg(not(target_arch = "wasm32"))]
fn kept_path() -> Option<std::path::PathBuf> {
    Some(ocs_base::config::config_dir()?.join("remote_config.json"))
}

#[cfg(not(target_arch = "wasm32"))]
fn read_kept() -> Kept {
    kept_path()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

#[cfg(not(target_arch = "wasm32"))]
fn write_kept(kept: &Kept) {
    let Some(path) = kept_path() else { return };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(text) = serde_json::to_string_pretty(kept) {
        let _ = std::fs::write(path, text);
    }
}

/// Put the kept answer in force at start, before the network answers.
#[cfg(not(target_arch = "wasm32"))]
pub fn load_kept() {
    if firebase().is_none() {
        return;
    }
    if let Some(config) = read_kept().config {
        set(config);
    }
}

#[cfg(target_arch = "wasm32")]
pub fn load_kept() {}

/// Ask Firebase for the configuration, keep it and put it in force.
/// `None` when this build has no Firebase app or the request failed (the
/// kept answer then stays in force).
#[cfg(not(target_arch = "wasm32"))]
pub async fn refresh() -> Option<RemoteConfig> {
    std::thread::spawn(fetch).join().ok().flatten()
}

#[cfg(target_arch = "wasm32")]
pub async fn refresh() -> Option<RemoteConfig> {
    None
}

#[cfg(not(target_arch = "wasm32"))]
fn post(url: &str, headers: &[(&str, &str)], body: serde_json::Value) -> Option<serde_json::Value> {
    let mut request = crate::network::agent(std::time::Duration::from_secs(8))
        .post(url)
        .header("User-Agent", crate::network::USER_AGENT)
        .header("Content-Type", "application/json")
        .header("Accept", "application/json");
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let text = request.send(body.to_string()).ok()?.body_mut().read_to_string().ok()?;
    serde_json::from_str(&text).ok()
}

/// A new Firebase installation id: 17 random bytes whose first four bits
/// read 0111, in URL-safe base64, 22 characters.
#[cfg(not(target_arch = "wasm32"))]
fn new_fid() -> Option<String> {
    use base64::Engine as _;
    let mut bytes = [0u8; 17];
    getrandom::fill(&mut bytes).ok()?;
    bytes[0] = 0b0111_0000 | (bytes[0] & 0x0F);
    let encoded = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes);
    Some(encoded[..22].to_string())
}

#[cfg(not(target_arch = "wasm32"))]
fn fetch() -> Option<RemoteConfig> {
    const SDK: &str = "w:0.6.4";
    let (key, project, app) = firebase()?;
    let installations = format!("https://firebaseinstallations.googleapis.com/v1/projects/{project}/installations");
    let mut kept = read_kept();
    // An installation token: from the kept installation, or a new one.
    let token = kept
        .fid
        .clone()
        .zip(kept.refresh_token.clone())
        .and_then(|(fid, refresh)| {
            let auth = format!("FIS_v2 {refresh}");
            let answer = post(
                &format!("{installations}/{fid}/authTokens:generate"),
                &[("x-goog-api-key", key), ("Authorization", &auth)],
                serde_json::json!({ "installation": { "sdkVersion": SDK, "appId": app } }),
            )?;
            answer.get("token")?.as_str().map(|token| (fid, token.to_string()))
        })
        .or_else(|| {
            let answer = post(
                &installations,
                &[("x-goog-api-key", key)],
                serde_json::json!({ "fid": new_fid()?, "authVersion": "FIS_v2", "appId": app, "sdkVersion": SDK }),
            )?;
            let fid = answer.get("fid")?.as_str()?.to_string();
            kept.fid = Some(fid.clone());
            kept.refresh_token = answer.get("refreshToken")?.as_str().map(str::to_string);
            Some((fid, answer.get("authToken")?.get("token")?.as_str()?.to_string()))
        });
    let Some((fid, token)) = token else {
        write_kept(&kept);
        return None;
    };
    let answer = post(
        &format!("https://firebaseremoteconfig.googleapis.com/v1/projects/{project}/namespaces/firebase:fetch?key={key}"),
        &[],
        serde_json::json!({
            "sdk_version": "w:0.4.1",
            "app_instance_id": fid,
            "app_instance_id_token": token,
            "app_id": app,
            "language_code": "en-US",
        }),
    );
    let Some(answer) = answer else {
        write_kept(&kept);
        return None;
    };
    // A project with no template, or an empty one, switches nothing off.
    let config = answer
        .get("entries")
        .and_then(|entries| entries.as_object())
        .map(parse_entries)
        .unwrap_or_default();
    kept.config = Some(config.clone());
    write_kept(&kept);
    set(config.clone());
    Some(config)
}

