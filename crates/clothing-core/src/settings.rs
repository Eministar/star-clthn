use crate::error::Result;
use crate::fsutil;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    /// `system`, `de` or `en`
    pub language: String,
    /// `system`, `light` or `dark`
    pub theme: String,
    /// Worker threads for file processing, 0 = automatic.
    pub worker_threads: usize,
    /// Textures larger than this edge length are reported as optimisation.
    pub max_texture_size: u32,
    /// Create a database backup when opening a project if the last one is older (hours).
    pub auto_backup_hours: u32,
    /// Number of automatic backups to keep.
    pub backups_to_keep: usize,
    /// Default folder for new projects.
    pub projects_dir: Option<String>,
    pub gta_dir: Option<String>,
    pub freemode_dir: Option<String>,
    /// Watch the source folders of the open project and re-import changes.
    pub watch_sources: bool,
    /// Persistent preview image cache budget. Zero disables caching.
    pub thumbnail_cache_mib: u32,
    /// MCP server (AI assistants).
    pub mcp: McpSettings,
}

/// What a connected AI assistant may do.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, Default)]
#[serde(rename_all = "lowercase")]
pub enum McpPermission {
    /// Analyse projects, clothing, textures, previews, issues, metadata.
    #[default]
    Read,
    /// Additionally import, edit, optimise and build (with plan confirmation).
    Edit,
    /// Additionally destructive operations (deleting variants, lossy fixes, restoring backups).
    Full,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct McpSettings {
    /// Run the Streamable HTTP endpoint inside the desktop app.
    pub http_enabled: bool,
    pub port: u16,
    /// Listen on all interfaces instead of 127.0.0.1 only (token required).
    pub allow_network: bool,
    /// Require the bearer token also for local connections.
    pub require_token: bool,
    pub token: String,
    pub permission: McpPermission,
    /// Folders the assistant may read from / write to besides the projects
    /// folder and the source folders of the open project.
    pub allowed_folders: Vec<String>,
    /// Open a window that shows what the assistant does.
    pub live_view: bool,
}

impl Default for McpSettings {
    fn default() -> Self {
        Self {
            http_enabled: false,
            port: 47821,
            allow_network: false,
            require_token: false,
            token: String::new(),
            permission: McpPermission::Read,
            allowed_folders: Vec::new(),
            live_view: true,
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: "system".into(),
            theme: "system".into(),
            worker_threads: 0,
            max_texture_size: 2048,
            auto_backup_hours: 24,
            backups_to_keep: 20,
            projects_dir: None,
            gta_dir: None,
            freemode_dir: None,
            watch_sources: false,
            thumbnail_cache_mib: 128,
            mcp: McpSettings::default(),
        }
    }
}

/// Identify a local PC Legacy installation without reading game assets into the project.
pub fn gta_installation(selected: Option<&str>) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(path) = selected {
        candidates.push(PathBuf::from(path));
    } else {
        if let Some(dir) = dirs::data_local_dir() {
            if let Ok(ini) = fsutil::read_limited(&dir.join("FiveM/FiveM.app/CitizenFX.ini"), 65536)
            {
                for line in String::from_utf8_lossy(&ini).lines() {
                    if let Some(root) = line.trim().strip_prefix("IVPath=") {
                        candidates.push(PathBuf::from(root.trim()));
                    }
                }
            }
        }
        for var in ["ProgramFiles", "ProgramFiles(x86)"] {
            if let Some(root) = std::env::var_os(var) {
                for sub in [
                    "Steam/steamapps/common/Grand Theft Auto V",
                    "Rockstar Games/Grand Theft Auto V",
                    "Epic Games/GTAV",
                ] {
                    candidates.push(PathBuf::from(&root).join(sub));
                }
            }
        }
    }
    candidates.into_iter().find(|p| {
        p.is_absolute()
            && !p.to_string_lossy().starts_with(r"\\")
            && p.join("GTA5.exe").is_file()
            && p.join("x64v.rpf").is_file()
    })
}

impl Settings {
    pub fn effective_workers(&self) -> usize {
        if self.worker_threads > 0 {
            return self.worker_threads.min(64);
        }
        // Leave headroom for the UI; I/O bound work rarely benefits from > 8 threads.
        std::thread::available_parallelism()
            .map(|n| n.get().saturating_sub(1))
            .unwrap_or(2)
            .clamp(1, 8)
    }
}

#[derive(Debug, Clone)]
pub struct AppPaths {
    pub data_dir: PathBuf,
}

impl AppPaths {
    pub fn default_location() -> Self {
        let base = dirs::data_dir().unwrap_or_else(std::env::temp_dir);
        Self {
            data_dir: base.join("StarClothingManager"),
        }
    }
    pub fn at(dir: impl Into<PathBuf>) -> Self {
        Self {
            data_dir: dir.into(),
        }
    }
    pub fn settings_file(&self) -> PathBuf {
        self.data_dir.join("settings.json")
    }
    pub fn recent_file(&self) -> PathBuf {
        self.data_dir.join("recent-projects.json")
    }
    pub fn logs_dir(&self) -> PathBuf {
        self.data_dir.join("logs")
    }
    pub fn mcp_dir(&self) -> PathBuf {
        self.data_dir.join("mcp")
    }
    pub fn default_projects_dir(&self) -> PathBuf {
        dirs::document_dir()
            .unwrap_or_else(|| self.data_dir.clone())
            .join("Clothing Projects")
    }
}

pub fn load(path: &Path) -> Settings {
    fsutil::read_json(path).unwrap_or_default()
}

pub fn save(path: &Path, s: &Settings) -> Result<()> {
    fsutil::write_json_atomic(path, s)
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct RecentProjects {
    pub entries: Vec<RecentEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RecentEntry {
    pub path: String,
    pub name: String,
    pub last_opened: String,
}

impl RecentProjects {
    pub fn touch(&mut self, path: &str, name: &str) {
        self.entries.retain(|e| !e.path.eq_ignore_ascii_case(path));
        self.entries.insert(
            0,
            RecentEntry {
                path: path.into(),
                name: name.into(),
                last_opened: chrono::Utc::now().to_rfc3339(),
            },
        );
        self.entries.truncate(30);
    }
    pub fn remove(&mut self, path: &str) {
        self.entries.retain(|e| !e.path.eq_ignore_ascii_case(path));
    }
}
