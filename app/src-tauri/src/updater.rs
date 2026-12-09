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
    /// Download and install found updates without asking.
    pub auto_install: bool,
    /// RFC 3339 time of the last successful check.
    pub last_check: Option<String>,
}

impl Default for UpdatePrefs {
    fn default() -> Self {
        Self {
            auto_check: true,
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
        *self.prefs.lock().unwrap() = p.clone();
        let tmp = self.prefs_path.with_extension("json.tmp");
        if let Some(dir) = self.prefs_path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        std::fs::write(&tmp, serde_json::to_vec_pretty(p).unwrap()).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &self.prefs_path).map_err(|e| e.to_string())
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateStatus {
    current_version: String,
    /// False for local builds without an update source.
    configured: bool,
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
        date: u.date.map(|d| time_rfc3339(d.unix_timestamp().max(0) as u64)),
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
    if jobs_running {
        return Err(simple(
            "jobsRunning",
            "Es laufen noch Aufgaben (z. B. Import oder Build). Bitte warten, bis sie fertig sind.",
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
