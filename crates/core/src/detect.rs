//! Detección automática de Python, del motor Python y persistencia de configuración.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

use crate::models::{DetectedEnvironment, PathSource, UserConfig};

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const LEGACY_TEST_PYTHON: &str = r"E:\proyectos-test\pdfbridge\.venv\Scripts\python.exe";
const WORKSPACE_ENGINE: &str = r"E:\proyectos-rust\docbridge\engine\docbridge_engine.py";

pub fn exe_dir() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
}

pub fn config_file_path() -> PathBuf {
    if let Some(local) = exe_dir()
        .map(|dir| dir.join("docbridge_config.json"))
        .filter(|p| p.is_file())
    {
        return local;
    }
    if let Some(appdata) = std::env::var_os("APPDATA") {
        return PathBuf::from(appdata).join("docbridge").join("config.json");
    }
    if let Some(dir) = exe_dir() {
        return dir.join("docbridge_config.json");
    }
    PathBuf::from("docbridge_config.json")
}

pub fn load_config() -> UserConfig {
    let path = config_file_path();
    let Ok(raw) = fs::read_to_string(&path) else {
        return UserConfig::default();
    };
    serde_json::from_str::<UserConfig>(&raw).unwrap_or_default()
}

pub fn save_config(config: &UserConfig) -> Result<PathBuf, String> {
    let path = config_file_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("No se pudo crear la carpeta de configuración: {e}"))?;
    }
    let json = serde_json::to_string_pretty(config)
        .map_err(|e| format!("Error serializando configuración: {e}"))?;
    fs::write(&path, json).map_err(|e| format!("No se pudo guardar {}: {e}", path.display()))?;
    Ok(path)
}

pub fn detect_environment(config: &UserConfig) -> DetectedEnvironment {
    let (python_path, python_source) = detect_python(config.python_path.as_deref());
    let (engine_path, engine_source) = detect_engine(config.engine_path.as_deref());
    DetectedEnvironment {
        python_path,
        python_source,
        engine_path,
        engine_source,
        config_file: config_file_path(),
    }
}

pub fn detect_python(saved: Option<&Path>) -> (Option<PathBuf>, PathSource) {
    if let Some(p) = saved.filter(|p| p.is_file()) {
        return (Some(p.to_path_buf()), PathSource::Saved);
    }

    if let Some(dir) = exe_dir() {
        let candidate = dir.join(".venv").join("Scripts").join("python.exe");
        if candidate.is_file() {
            return (Some(candidate), PathSource::PortableExeVenv);
        }
        let candidate = dir.join("python").join("python.exe");
        if candidate.is_file() {
            return (Some(candidate), PathSource::PortablePython);
        }
    }

    if let Ok(cwd) = std::env::current_dir() {
        let candidate = cwd.join(".venv").join("Scripts").join("python.exe");
        if candidate.is_file() {
            return (Some(candidate), PathSource::WorkingDirVenv);
        }
    }

    if let Some(dir) = project_dir() {
        let candidate = dir.join(".venv/Scripts/python.exe");
        if candidate.is_file() {
            return (Some(candidate), PathSource::WorkingDirVenv);
        }
    }

    let legacy = PathBuf::from(LEGACY_TEST_PYTHON);
    if legacy.is_file() {
        return (Some(legacy), PathSource::LegacyTestVenv);
    }

    if let Some(from_path) = find_python_in_path() {
        return (Some(from_path), PathSource::SystemPath);
    }

    (None, PathSource::NotFound)
}

pub fn detect_engine(saved: Option<&Path>) -> (Option<PathBuf>, PathSource) {
    if let Some(p) = saved.filter(|p| p.is_file()) {
        return (Some(p.to_path_buf()), PathSource::Saved);
    }

    if let Some(dir) = exe_dir() {
        let candidate = dir.join("engine").join("docbridge_engine.py");
        if candidate.is_file() {
            return (Some(candidate), PathSource::PortableExeEngine);
        }
    }

    if let Ok(cwd) = std::env::current_dir() {
        let candidate = cwd.join("engine").join("docbridge_engine.py");
        if candidate.is_file() {
            return (Some(candidate), PathSource::WorkingDirEngine);
        }
    }

    let workspace = project_dir()
        .map(|dir| dir.join("engine/docbridge_engine.py"))
        .unwrap_or_else(|| PathBuf::from(WORKSPACE_ENGINE));
    if workspace.is_file() {
        return (Some(workspace), PathSource::WorkspaceEngine);
    }

    (None, PathSource::NotFound)
}

fn project_dir() -> Option<PathBuf> {
    let dir = exe_dir()?;
    let target = dir.parent()?;
    if target.file_name()? != "target" {
        return None;
    }
    Some(target.parent()?.to_path_buf())
}

fn find_python_in_path() -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    let dirs: Vec<PathBuf> = std::env::split_paths(&path_var).collect();

    #[cfg(windows)]
    let names = ["python.exe", "py.exe"];
    #[cfg(not(windows))]
    let names = ["python3", "python"];

    for name in names {
        for dir in &dirs {
            let dir_lower = dir.to_string_lossy().to_ascii_lowercase();
            // Evita el alias fantasma de Microsoft Store si existe otro intérprete real.
            if dir_lower.contains("\\windowsapps") {
                continue;
            }
            let candidate = dir.join(name);
            if candidate.is_file() {
                if let Some(resolved) = probe_python_executable(&candidate) {
                    return Some(resolved);
                }
            }
        }
    }
    None
}

fn probe_python_executable(candidate: &Path) -> Option<PathBuf> {
    let mut cmd = Command::new(candidate);
    cmd.args(["-c", "import sys; print(sys.executable)"]);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    let resolved = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if resolved.is_empty() {
        Some(candidate.to_path_buf())
    } else {
        let p = PathBuf::from(resolved);
        if p.is_file() {
            Some(p)
        } else {
            Some(candidate.to_path_buf())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_config_roundtrip_json() {
        let cfg = UserConfig {
            presets: Default::default(),
            python_path: Some(PathBuf::from(r"C:\Python312\python.exe")),
            engine_path: Some(PathBuf::from(r"E:\docbridge\engine\docbridge_engine.py")),
        };
        let raw = serde_json::to_string(&cfg).expect("debe serializar");
        let parsed: UserConfig = serde_json::from_str(&raw).expect("debe deserializar");
        assert_eq!(parsed, cfg);
    }

    #[test]
    fn missing_saved_path_falls_back_gracefully() {
        let missing = PathBuf::from(r"Z:\ruta_que_no_existe_12345\python.exe");
        let (_found, source) = detect_python(Some(&missing));
        assert_ne!(source, PathSource::Saved);
    }
}
