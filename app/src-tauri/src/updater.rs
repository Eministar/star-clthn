//! Automatic updates via the official Tauri updater plugin.
//!
//! * Update source: GitHub Releases (`latest.json` written by the release
//!   workflow). The endpoint is fixed at build time from `STAR_UPDATE_REPO`
//!   (`owner/name`) or `STAR_UPDATE_ENDPOINT`; local builds without either
//!   have updates switched off instead of pointing at a placeholder.
//! * Every package is verified against the public key embedded in
//!   `tauri.conf.json` before it is installed. Damaged or wrongly signed
//!   packages are rejected by the plugin; nothing is installed in that case.
//! * The web UI has no direct access to the updater – only these commands.
//! * Projects, settings and databases live in the data folder, which the
//!   installer never touches.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_updater::{Update, UpdaterExt};

/// Update endpoint compiled into this build, if any.
pub fn endpoint() -> Option<String> {
    if let Some(e) = option_env!("STAR_UPDATE_ENDPOINT").filter(|e| !e.trim().is_empty()) {
        return Some(e.trim().to_string());
    }
    option_env!("STAR_UPDATE_REPO")
        .map(str::trim)
        .filter(|r| is_repo_slug(r))
        .map(|r| format!("https://github.com/{r}/releases/latest/download/latest.json"))
}

/// Ending of the signed update package on a release. Windows gets the NSIS
/// installer, macOS the packed universal app (Intel and Apple Silicon).
const PACKAGE_SUFFIX: &str = if cfg!(target_os = "macos") {
    "_universal.app.tar.gz"
} else {
    "_x64-setup.exe"
};

fn package_name(v: impl std::fmt::Display) -> String {
    format!("STAR.Clothing.Manager_{v}{PACKAGE_SUFFIX}")
}

/// `owner/name` with GitHub's allowed characters.
fn is_repo_slug(r: &str) -> bool {
    let mut parts = r.split('/');
    let ok = |s: Option<&str>| {
        s.map(|s| {
            !s.is_empty()
                && s.chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        })
        .unwrap_or(false)
    };
    ok(parts.next()) && ok(parts.next()) && parts.next().is_none()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct UpdatePrefs {
    /// Check for updates when the app starts.
    pub auto_check: bool,
    pub candidates: bool,
    /// Download and install found updates without asking.
    pub auto_install: bool,
    /// RFC 3339 time of the last successful check.
    pub last_check: Option<String>,
}

impl Default for UpdatePrefs {
    fn default() -> Self {
        Self {
            auto_check: true,
            candidates: false,
            auto_install: false,
            last_check: None,
        }
    }
}

pub struct UpdaterState {
    prefs_path: PathBuf,
    prefs: Mutex<UpdatePrefs>,
    /// Update found by the last check, kept for installation.
    pending: Mutex<Option<Update>>,
    busy: AtomicBool,
}

impl UpdaterState {
    pub fn new(data_dir: PathBuf) -> Self {
        let prefs_path = data_dir.join("updater.json");
        let prefs = std::fs::read(&prefs_path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        Self {
            prefs_path,
            prefs: Mutex::new(prefs),
            pending: Mutex::new(None),
            busy: AtomicBool::new(false),
        }
    }

    pub fn prefs(&self) -> UpdatePrefs {
        self.prefs.lock().unwrap().clone()
    }

    fn save(&self, p: &UpdatePrefs) -> Result<(), String> {
        let mut current = self.prefs.lock().unwrap();
        let tmp = self.prefs_path.with_extension("json.tmp");
        if let Some(dir) = self.prefs_path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        std::fs::write(&tmp, serde_json::to_vec_pretty(p).unwrap()).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &self.prefs_path).map_err(|e| e.to_string())?;
        *current = p.clone();
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateStatus {
    current_version: String,
    /// False for local builds without an update source.
    configured: bool,
    catalog: bool,
    /// See [`PACKAGE_SUFFIX`]; the UI suggests a file name with it.
    package_suffix: &'static str,
    endpoint: Option<String>,
    prefs: UpdatePrefs,
    available: Option<AvailableUpdate>,
    busy: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AvailableUpdate {
    version: String,
    date: Option<String>,
    notes: Option<String>,
}

fn available(u: &Update) -> AvailableUpdate {
    AvailableUpdate {
        version: u.version.clone(),
        date: u
            .date
            .map(|d| time_rfc3339(d.unix_timestamp().max(0) as u64)),
        notes: u.body.clone().filter(|b| !b.trim().is_empty()),
    }
}

impl UpdateStatus {
    pub fn has_update(&self) -> bool {
        self.available.is_some()
    }
}

pub fn status(app: &AppHandle, st: &UpdaterState) -> UpdateStatus {
    UpdateStatus {
        current_version: app.package_info().version.to_string(),
        configured: endpoint().is_some(),
        catalog: repository().is_some(),
        package_suffix: PACKAGE_SUFFIX,
        endpoint: endpoint(),
        prefs: st.prefs(),
        available: st.pending.lock().unwrap().as_ref().map(available),
        busy: st.busy.load(Ordering::SeqCst),
    }
}

/// Error codes the UI turns into readable messages.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateError {
    code: &'static str,
    message: String,
}

fn classify(e: &tauri_plugin_updater::Error) -> UpdateError {
    use tauri_plugin_updater::Error as E;
    let code = match e {
        E::Minisign(_) | E::Base64(_) | E::SignatureUtf8(_) => "signature",
        E::Reqwest(_) | E::Network(_) => "network",
        E::ReleaseNotFound => "noRelease",
        E::TargetNotFound(_) | E::TargetsNotFound(_) => "noTarget",
        E::Semver(_) | E::Serialization(_) => "badManifest",
        E::Io(_) => "io",
        E::InsecureTransportProtocol => "insecure",
        E::UnsupportedOs | E::UnsupportedArch => "unsupported",
        _ => "other",
    };
    UpdateError {
        code,
        message: e.to_string(),
    }
}

fn simple(code: &'static str, message: impl Into<String>) -> UpdateError {
    UpdateError {
        code,
        message: message.into(),
    }
}

/// Guard that clears the busy flag.
struct Busy<'a>(&'a AtomicBool);
impl Drop for Busy<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

fn begin(st: &UpdaterState) -> Result<Busy<'_>, UpdateError> {
    if st.busy.swap(true, Ordering::SeqCst) {
        return Err(simple(
            "busy",
            "Es läuft bereits eine Update-Prüfung oder Installation.",
        ));
    }
    Ok(Busy(&st.busy))
}

pub async fn check(app: &AppHandle) -> Result<UpdateStatus, UpdateError> {
    let st = app.state::<UpdaterState>();
    let Some(url) = endpoint() else {
        return Err(simple(
            "notConfigured",
            "Dieser Build hat keine Update-Quelle (lokaler Build).",
        ));
    };
    let _busy = begin(&st)?;
    let target = if st.prefs().candidates && repository().is_some() {
        releases().await?.into_iter().next()
    } else {
        None
    };
    let url = if let Some(v) = &target {
        manifest(v)?
    } else {
        url
    };
    let url = url
        .parse()
        .map_err(|e| simple("badEndpoint", format!("{url}: {e}")))?;
    let updater = app
        .updater_builder()
        .endpoints(vec![url])
        .map_err(|e| classify(&e))?
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| classify(&e))?;
    let found = updater.check().await.map_err(|e| classify(&e))?;
    if let (Some(target), Some(update)) = (&target, &found) {
        validate_target(update, target)?;
    }
    tracing::info!(
        found = found.as_ref().map(|u| u.version.as_str()),
        "update check"
    );
    *st.pending.lock().unwrap() = found;
    let mut p = st.prefs();
    p.last_check = Some(chrono_now());
    let _ = st.save(&p);
    drop(_busy);
    Ok(status(app, &st))
}

fn chrono_now() -> String {
    // RFC 3339 without pulling chrono into the app crate
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    time_rfc3339(now)
}

/// Seconds since the epoch → `YYYY-MM-DDTHH:MM:SSZ` (proleptic Gregorian, UTC).
fn time_rfc3339(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    // civil-from-days (H. Hinnant)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Progress {
    downloaded: u64,
    total: Option<u64>,
    phase: &'static str,
}

/// Download, verify and install the update found by the last check, then
/// restart. On Windows the installer runs in passive mode and the app exits.
pub async fn install(app: &AppHandle) -> Result<(), UpdateError> {
    let st = app.state::<UpdaterState>();
    let _busy = begin(&st)?;
    let update = st.pending.lock().unwrap().clone().ok_or_else(|| {
        simple(
            "noUpdate",
            "Kein Update gefunden. Bitte zuerst nach Updates suchen.",
        )
    })?;
    apply(app, &st, update, None).await
}

async fn apply(
    app: &AppHandle,
    st: &UpdaterState,
    update: Update,
    save: Option<PathBuf>,
) -> Result<(), UpdateError> {
    let jobs_running = app
        .try_state::<crate::AppState>()
        .map(|s| {
            s.engine
                .jobs
                .list()
                .iter()
                .any(|j| j.status == clothing_core::jobs::JobStatus::Running)
        })
        .unwrap_or(false);
    if save.is_none() && (jobs_running || unsafe_to_restart(app)) {
        return Err(simple(
            "jobsRunning",
            "Bitte offene Texture-Studio-Änderungen speichern und laufende Aufgaben abschließen.",
        ));
    }
    let handle = app.clone();
    let mut downloaded = 0u64;
    let bytes = update
        .download(
            move |chunk, total| {
                downloaded += chunk as u64;
                let _ = handle.emit(
                    "update-progress",
                    Progress {
                        downloaded,
                        total,
                        phase: "download",
                    },
                );
            },
            {
                let handle = app.clone();
                move || {
                    let _ = handle.emit(
                        "update-progress",
                        Progress {
                            downloaded: 0,
                            total: None,
                            phase: "verify",
                        },
                    );
                }
            },
        )
        .await
        .map_err(|e| {
            // Next attempt starts with a fresh check (new manifest, new URL).
            *st.pending.lock().unwrap() = None;
            let err = classify(&e);
            tracing::warn!(code = err.code, error = %e, "update download rejected");
            err
        })?;
    // `download` has verified the signature at this point.
    if let Some(path) = save {
        use std::io::Write;
        let io = |e: std::io::Error| simple("io", e.to_string());
        let mut tmp =
            tempfile::NamedTempFile::new_in(path.parent().ok_or_else(|| simple("io", "Path"))?)
                .map_err(io)?;
        tmp.write_all(&bytes).map_err(io)?;
        tmp.persist_noclobber(&path).map_err(|e| io(e.error))?;
        return Ok(());
    }
    if unsafe_to_restart(app) {
        return Err(simple(
            "jobsRunning",
            "Bitte laufende Aufgaben abschließen.",
        ));
    }
    if semver::Version::parse(&update.version).is_ok_and(|v| v < app.package_info().version) {
        let mut p = st.prefs();
        p.auto_install = false;
        st.save(&p).map_err(|e| simple("io", e))?;
    }
    tracing::info!(version = %update.version, bytes = bytes.len(), "update downloaded and verified, installing");
    let _ = app.emit(
        "update-progress",
        Progress {
            downloaded: bytes.len() as u64,
            total: Some(bytes.len() as u64),
            phase: "install",
        },
    );
    update.install(bytes).map_err(|e| {
        *st.pending.lock().unwrap() = None;
        let err = classify(&e);
        tracing::warn!(code = err.code, error = %e, "update installation failed");
        err
    })?;
    // Windows: the installer has taken over and the process is ending.
    app.restart();
}

fn unsafe_to_restart(app: &AppHandle) -> bool {
    let s = app.state::<crate::AppState>();
    s.engine
        .studio_info()
        .ok()
        .flatten()
        .is_some_and(|x| x.dirty)
        || s.engine
            .jobs
            .list()
            .iter()
            .any(|j| j.status == clothing_core::jobs::JobStatus::Running)
}
fn repository() -> Option<&'static str> {
    if option_env!("STAR_UPDATE_ENDPOINT").is_some_and(|s| !s.trim().is_empty()) {
        return None;
    }
    option_env!("STAR_UPDATE_REPO")
        .map(str::trim)
        .filter(|s| is_repo_slug(s))
}
fn version(raw: &str) -> Option<semver::Version> {
    let v = semver::Version::parse(raw).ok()?;
    if !v.build.is_empty()
        || (!v.pre.is_empty()
            && !v
                .pre
                .as_str()
                .strip_prefix("rc.")
                .is_some_and(|n| n.parse::<u32>().is_ok()))
    {
        return None;
    }
    Some(v)
}
fn parse_releases(value: serde_json::Value) -> Vec<String> {
    let mut list = std::collections::BTreeSet::new();
    for row in value.as_array().into_iter().flatten() {
        if row["draft"] != false {
            continue;
        }
        let Some(v) = row["tag_name"]
            .as_str()
            .and_then(|x| x.strip_prefix('v'))
            .and_then(version)
        else {
            continue;
        };
        if row["prerelease"] != !v.pre.is_empty() {
            continue;
        }
        let Some(assets) = row["assets"].as_array() else {
            continue;
        };
        let package = package_name(&v);
        if ["latest.json", &package, &format!("{package}.sig")]
            .iter()
            .all(|n| assets.iter().any(|a| a["name"] == *n))
        {
            list.insert(v);
        }
    }
    list.into_iter().rev().map(|v| v.to_string()).collect()
}
async fn releases() -> Result<Vec<String>, UpdateError> {
    let repo = repository().ok_or_else(|| simple("notConfigured", "GitHub"))?;
    let network = |e: reqwest::Error| simple("network", e.to_string());
    let _ = rustls::crypto::ring::default_provider().install_default();
    let client = reqwest::Client::builder()
        .user_agent("STAR-Clothing-Manager")
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(network)?;
    let mut data = client
        .get(format!(
            "https://api.github.com/repos/{repo}/releases?per_page=100"
        ))
        .send()
        .await
        .map_err(network)?
        .error_for_status()
        .map_err(network)?;
    let mut body = Vec::new();
    while let Some(chunk) = data.chunk().await.map_err(network)? {
        if body.len() + chunk.len() > 8 * 1024 * 1024 {
            return Err(simple("network", "Release catalog exceeds limit"));
        }
        body.extend_from_slice(&chunk);
    }
    let list = parse_releases(
        serde_json::from_slice(&body).map_err(|e| simple("network", e.to_string()))?,
    );
    if list.is_empty() {
        return Err(simple("network", "No compatible releases for this system"));
    }
    Ok(list)
}
fn manifest(v: &str) -> Result<String, UpdateError> {
    let repo = repository().ok_or_else(|| simple("notConfigured", "GitHub"))?;
    let v = version(v).ok_or_else(|| simple("badEndpoint", "Version"))?;
    Ok(format!(
        "https://github.com/{repo}/releases/download/v{v}/latest.json"
    ))
}
fn validate_target(update: &Update, v: &str) -> Result<(), UpdateError> {
    let expected = manifest(v)?.replace("latest.json", &package_name(v));
    if update.version != v
        || update.download_url.as_str() != expected
        || update.signature.is_empty()
    {
        return Err(simple("signature", "Unexpected version or package"));
    }
    Ok(())
}
#[tauri::command]
pub async fn update_versions() -> Result<Vec<String>, UpdateError> {
    releases().await
}

#[tauri::command]
pub fn update_channel(app: AppHandle, candidates: bool) -> Result<UpdateStatus, UpdateError> {
    let st = app.state::<UpdaterState>();
    let guard = begin(&st)?;
    let mut p = st.prefs();
    p.candidates = candidates;
    p.auto_install = false;
    p.last_check = None;
    st.save(&p).map_err(|e| simple("io", e))?;
    *st.pending.lock().unwrap() = None;
    drop(guard);
    Ok(status(&app, &st))
}

#[tauri::command]
pub async fn update_switch(
    app: AppHandle,
    target: String,
    save: Option<PathBuf>,
) -> Result<(), UpdateError> {
    let st = app.state::<UpdaterState>();
    let _guard = begin(&st)?;
    if save.as_ref().is_some_and(|p| {
        !p.is_absolute()
            || p.exists()
            || PACKAGE_SUFFIX.rsplit('.').next()
                != p.extension()
                    .map(|x| x.to_string_lossy().to_ascii_lowercase())
                    .as_deref()
    }) {
        return Err(simple("io", "Choose a new installer path"));
    }
    if !releases().await?.contains(&target) {
        return Err(simple("noUpdate", "Release unavailable"));
    }
    let url = manifest(&target)?
        .parse()
        .map_err(|_| simple("badEndpoint", "URL"))?;
    let wanted = target.clone();
    let update = app
        .updater_builder()
        .endpoints(vec![url])
        .map_err(|e| classify(&e))?
        .version_comparator(move |_, remote| remote.version.to_string() == wanted)
        .timeout(Duration::from_secs(90))
        .build()
        .map_err(|e| classify(&e))?
        .check()
        .await
        .map_err(|e| classify(&e))?
        .ok_or_else(|| simple("noUpdate", "Release unavailable"))?;
    validate_target(&update, &target)?;
    apply(&app, &st, update, save).await
}

pub fn set_prefs(
    st: &UpdaterState,
    auto_check: bool,
    auto_install: bool,
) -> Result<UpdatePrefs, String> {
    let mut p = st.prefs();
    p.auto_check = auto_check;
    p.auto_install = auto_install;
    st.save(&p)?;
    Ok(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stable_rc_and_rollback_catalog() {
        let row=|v:&str|serde_json::json!({"tag_name":format!("v{v}"),"draft":false,"prerelease":v.contains("-rc."),"assets":[
            {"name":"latest.json"},{"name":package_name(v)},{"name":format!("{}.sig",package_name(v))}
        ]});
        let mut hidden=row("1.0.0");
        hidden["draft"]=serde_json::json!(true);
        let mut unsigned=row("2.0.0");
        unsigned["assets"].as_array_mut().unwrap().pop();
        assert_eq!(parse_releases(serde_json::json!([hidden,unsigned,row("0.3.0-rc.2"),row("0.2.9"),row("0.3.0-rc.10"),row("0.3.0"),row("0.3.0-beta.1")])),
            ["0.3.0","0.3.0-rc.10","0.3.0-rc.2","0.2.9"]);
        assert!(version("../v1").is_none());
        let old:UpdatePrefs=serde_json::from_str(r#"{"autoCheck":true,"autoInstall":true}"#).unwrap();
        assert!(!old.candidates && old.auto_install);
    }

    #[test]
    fn repo_slugs() {
        assert!(is_repo_slug("star-dev/STAR_CLTHN"));
        assert!(is_repo_slug("a.b/c-d_e"));
        assert!(!is_repo_slug("owner"));
        assert!(!is_repo_slug("a/b/c"));
        assert!(!is_repo_slug("a/b?x=1"));
        assert!(!is_repo_slug("/b"));
    }

    #[test]
    fn rfc3339() {
        assert_eq!(time_rfc3339(0), "1970-01-01T00:00:00Z");
        assert_eq!(time_rfc3339(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(time_rfc3339(1_796_839_200), "2026-12-09T18:00:00Z");
    }

    #[test]
    fn prefs_roundtrip_and_defaults() {
        let dir = std::env::temp_dir().join(format!("star-upd-{}", uuid::Uuid::new_v4().simple()));
        let st = UpdaterState::new(dir.clone());
        assert!(st.prefs().auto_check);
        assert!(!st.prefs().auto_install);
        set_prefs(&st, false, true).unwrap();
        let again = UpdaterState::new(dir.clone());
        assert!(!again.prefs().auto_check);
        assert!(again.prefs().auto_install);
        // broken file → defaults, no crash
        std::fs::write(dir.join("updater.json"), b"{not json").unwrap();
        assert!(UpdaterState::new(dir.clone()).prefs().auto_check);
        let _ = std::fs::remove_dir_all(dir);
    }
}
