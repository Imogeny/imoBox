use std::fs;
use std::path::{Path, PathBuf};

use directories::ProjectDirs;
use tracing::{info, warn};

use crate::error::CoreError;
use crate::model::AppState;

/// Portable-first application directory resolver and atomic JSON state store.
#[derive(Debug, Clone)]
pub struct AppPaths {
    pub root_dir: PathBuf,
    pub data_dir: PathBuf,
    pub runtime_dir: PathBuf,
    pub bin_dir: PathBuf,
}

impl AppPaths {
    /// Uses a portable layout next to the executable (or CWD during `cargo run`)
    /// when writable; inside a macOS `.app` bundle, always stores writable data under
    /// `~/Library/Application Support/imoBox` while reading bundled cores from
    /// `Contents/Resources/bin` so code signatures are never modified.
    pub fn discover() -> Self {
        #[cfg(target_os = "macos")]
        if let Some(bundle_resources_bin) = Self::detect_macos_bundle_bin() {
            let base_dir = ProjectDirs::from("com", "imobox", "imoBox")
                .map(|p| p.data_local_dir().to_path_buf())
                .unwrap_or_else(|| PathBuf::from("/tmp/imoBox"));
            return Self {
                data_dir: base_dir.join("data"),
                runtime_dir: base_dir.join("runtime"),
                bin_dir: bundle_resources_bin,
                root_dir: base_dir,
            };
        }

        let base_dir = Self::detect_portable_root().unwrap_or_else(|| {
            ProjectDirs::from("com", "imobox", "imoBox")
                .map(|p| p.data_local_dir().to_path_buf())
                .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
        });

        Self {
            data_dir: base_dir.join("data"),
            runtime_dir: base_dir.join("runtime"),
            bin_dir: base_dir.join("bin"),
            root_dir: base_dir,
        }
    }

    #[cfg(target_os = "macos")]
    fn detect_macos_bundle_bin() -> Option<PathBuf> {
        let exe = std::env::current_exe().ok()?;
        let macos_dir = exe.parent()?;
        if macos_dir.file_name().and_then(|n| n.to_str()) != Some("MacOS") {
            return None;
        }
        let contents_dir = macos_dir.parent()?;
        if contents_dir.file_name().and_then(|n| n.to_str()) != Some("Contents") {
            return None;
        }
        Some(contents_dir.join("Resources").join("bin"))
    }

    fn detect_portable_root() -> Option<PathBuf> {
        // 1. During development (`cargo run`), prefer workspace root if Cargo.toml exists in CWD
        if let Ok(cwd) = std::env::current_dir() {
            if cwd.join("Cargo.toml").exists() {
                return Some(cwd);
            }
        }
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                // 2. If launched directly from `<workspace>/target/release` or `target/debug`,
                // resolve up to `<workspace>` so `bin/` and `data/` are shared consistently.
                if let Some(workspace_root) = dir.parent().and_then(|p| p.parent()) {
                    if workspace_root.join("Cargo.toml").exists() {
                        return Some(workspace_root.to_path_buf());
                    }
                }
                // 3. In standalone packaged release folders, prefer exe directory if writable
                let probe = dir.join(".imobox_write_probe");
                if fs::write(&probe, b"").is_ok() {
                    let _ = fs::remove_file(&probe);
                    return Some(dir.to_path_buf());
                }
            }
        }
        None
    }

    pub fn ensure_dirs(&self) -> Result<(), CoreError> {
        for dir in [&self.data_dir, &self.runtime_dir] {
            fs::create_dir_all(dir)
                .map_err(|e| CoreError::Storage(format!("failed to create {}: {e}", dir.display())))?;
        }
        // `bin_dir` may live inside a read-only macOS `.app/Contents/Resources/bin`; ignore create error if already present
        if !self.bin_dir.exists() {
            let _ = fs::create_dir_all(&self.bin_dir);
        }
        Ok(())
    }

    pub fn state_file(&self) -> PathBuf {
        self.data_dir.join("state.json")
    }

    /// Resolves a configured core binary path relative to `root_dir`,
    /// with fallback search in `bin/`, PATH, and common local install locations.
    pub fn resolve_binary(&self, configured: &str, default_exe_name: &str) -> PathBuf {
        let p = PathBuf::from(configured);
        if p.is_absolute() && p.exists() {
            return p;
        }
        let rel = self.root_dir.join(&p);
        if rel.exists() {
            return rel;
        }
        let in_bin = self.bin_dir.join(default_exe_name);
        if in_bin.exists() {
            return in_bin;
        }
        // Return resolved relative path even if missing so callers get a clean path to report
        if p.is_absolute() {
            p
        } else {
            rel
        }
    }
}

#[derive(Debug, Clone)]
pub struct StateStore {
    paths: AppPaths,
}

impl StateStore {
    pub fn new(paths: AppPaths) -> Self {
        Self { paths }
    }

    pub fn paths(&self) -> &AppPaths {
        &self.paths
    }

    pub fn load(&self) -> AppState {
        let file = self.paths.state_file();
        if !file.exists() {
            info!("state file not found at {}, using defaults", file.display());
            return AppState::default_initialized();
        }
        match fs::read_to_string(&file) {
            Ok(content) => match serde_json::from_str::<AppState>(&content) {
                Ok(mut state) => {
                    state.ensure_default_group();
                    state
                }
                Err(e) => {
                    warn!("failed to parse {}: {e}; backing up corrupt file", file.display());
                    let backup = file.with_extension("json.bak");
                    let _ = fs::copy(&file, backup);
                    AppState::default_initialized()
                }
            },
            Err(e) => {
                warn!("failed to read {}: {e}; using defaults", file.display());
                AppState::default_initialized()
            }
        }
    }

    pub fn save(&self, state: &AppState) -> Result<(), CoreError> {
        self.paths.ensure_dirs()?;
        let file = self.paths.state_file();
        let tmp = file.with_extension("json.tmp");
        let json = serde_json::to_string_pretty(state)
            .map_err(|e| CoreError::Storage(format!("serialize state failed: {e}")))?;

        fs::write(&tmp, json)
            .map_err(|e| CoreError::Storage(format!("write temp state failed: {e}")))?;

        replace_file_atomically(&tmp, &file)?;
        Ok(())
    }
}

fn replace_file_atomically(tmp: &Path, target: &Path) -> Result<(), CoreError> {
    if let Err(_first_err) = fs::rename(tmp, target) {
        // On Windows, fs::rename can fail if target exists; remove target then rename.
        if target.exists() {
            let _ = fs::remove_file(target);
        }
        fs::rename(tmp, target).map_err(|e| {
            CoreError::Storage(format!(
                "failed to replace {} with {}: {e}",
                target.display(),
                tmp.display()
            ))
        })?;
    }
    Ok(())
}
