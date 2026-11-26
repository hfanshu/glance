//! Config persistence: atomic write (tmp → fsync → rename) with a `.bak` of the
//! previous good file, plus a dirty flag so the caller can batch saves.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::RwLock;

use anyhow::{Context, Result};

use super::migrate;
use super::schema::AppConfig;

pub struct ConfigStore {
    path: PathBuf,
    data: RwLock<AppConfig>,
    dirty: AtomicBool,
    /// Whether a config file existed at startup. Drives first-run seeding.
    existed: bool,
}

impl ConfigStore {
    /// Loads `path`, falling back to defaults. A corrupt file is preserved as
    /// `config.corrupt-<ts>.json` instead of being silently overwritten.
    pub fn load(path: PathBuf) -> Self {
        let existed = path.exists();
        let mut migrated = false;
        let data = match fs::read_to_string(&path) {
            Ok(text) => {
                // Notepad and PowerShell both like writing a UTF-8 BOM; that is
                // an encoding detail, not a corrupt file, so never quarantine
                // a hand-edited config over it.
                let text = text.trim_start_matches('\u{feff}');
                if text.trim().is_empty() {
                    tracing::info!(path = %path.display(), "config is empty, using defaults");
                    AppConfig::default()
                } else {
                    match serde_json::from_str::<AppConfig>(text) {
                        Ok(mut cfg) => {
                            if migrate::migrate(&mut cfg) {
                                tracing::info!(path = %path.display(), version = cfg.schema_version, "config migrated");
                                migrated = true;
                            }
                            tracing::info!(path = %path.display(), widgets = cfg.widgets.len(), "config loaded");
                            cfg
                        }
                        Err(err) => {
                            tracing::error!(path = %path.display(), "config parse failed: {err}");
                            quarantine(&path);
                            AppConfig::default()
                        }
                    }
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                tracing::info!(path = %path.display(), "no config yet, using defaults");
                AppConfig::default()
            }
            Err(err) => {
                tracing::error!(path = %path.display(), "config read failed: {err}");
                AppConfig::default()
            }
        };

        Self {
            path,
            data: RwLock::new(data),
            dirty: AtomicBool::new(migrated),
            existed,
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// `false` only on a genuinely fresh install (no file, unreadable or corrupt).
    pub fn had_file(&self) -> bool {
        self.existed
    }

    pub fn snapshot(&self) -> AppConfig {
        self.read(|cfg| cfg.clone())
    }

    pub fn read<R>(&self, f: impl FnOnce(&AppConfig) -> R) -> R {
        let guard = self.data.read().unwrap_or_else(|e| e.into_inner());
        f(&guard)
    }

    pub fn mutate<R>(&self, f: impl FnOnce(&mut AppConfig) -> R) -> R {
        let out = {
            let mut guard = self.data.write().unwrap_or_else(|e| e.into_inner());
            f(&mut guard)
        };
        self.dirty.store(true, Ordering::Relaxed);
        out
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty.load(Ordering::Relaxed)
    }

    /// Writes the current in-memory config if it changed. Returns whether a write happened.
    pub fn flush(&self) -> Result<bool> {
        if !self.dirty.swap(false, Ordering::Relaxed) {
            return Ok(false);
        }
        let bytes = {
            let guard = self.data.read().unwrap_or_else(|e| e.into_inner());
            serde_json::to_vec_pretty(&*guard).context("serialize config")?
        };
        match write_atomic(&self.path, &bytes) {
            Ok(()) => Ok(true),
            Err(err) => {
                // Keep the dirty flag so the next flush retries.
                self.dirty.store(true, Ordering::Relaxed);
                Err(err)
            }
        }
    }
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).with_context(|| format!("create {}", parent.display()))?;
    }

    let tmp = path.with_extension("json.tmp");
    {
        let mut file = fs::File::create(&tmp).with_context(|| format!("create {}", tmp.display()))?;
        file.write_all(bytes)?;
        file.sync_all()?;
    }

    if path.exists() {
        let _ = fs::copy(path, path.with_extension("json.bak"));
    }

    fs::rename(&tmp, path).with_context(|| format!("rename into {}", path.display()))?;
    Ok(())
}

fn quarantine(path: &Path) {
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let target = path.with_file_name(format!("config.corrupt-{stamp}.json"));
    if fs::rename(path, &target).is_ok() {
        tracing::warn!(target = %target.display(), "corrupt config quarantined");
    }
}
