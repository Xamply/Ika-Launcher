use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use zip::ZipArchive;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SimpleMod {
    pub filename: String,
    pub filepath: String,
    pub display_name: String,
    pub version: String,
    pub size_str: String,
    pub is_disabled: bool,
}

fn format_size(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{} KB", (bytes / 1024).max(1))
    } else {
        format!("{bytes} B")
    }
}

fn parse_toml_field(text: &str, key: &str) -> Option<String> {
    for line in text.lines() {
        let t = line.trim();
        if let Some((k, v)) = t.split_once('=') {
            if k.trim() == key {
                return Some(v.trim().trim_matches('"').trim_matches('\'').to_string());
            }
        }
    }
    None
}

fn read_simple_mod(path: &Path) -> SimpleMod {
    let filename = path
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let is_disabled = filename.to_lowercase().ends_with(".disabled");
    let size_bytes = fs::metadata(path).map(|m| m.len()).unwrap_or(0);

    let fallback = filename
        .trim_end_matches(".disabled")
        .trim_end_matches(".jar")
        .replace(['-', '_'], " ");

    let mut display_name = fallback;
    let mut version = String::new();

    if let Ok(file) = File::open(path) {
        if let Ok(mut zip) = ZipArchive::new(file) {
            let mut found_fabric = false;
            if let Ok(mut entry) = zip.by_name("fabric.mod.json") {
                found_fabric = true;
                let mut s = String::new();
                if entry.read_to_string(&mut s).is_ok() {
                    if let Ok(val) = serde_json::from_str::<Value>(&s) {
                        if let Some(n) = val.get("name").and_then(|v| v.as_str()) {
                            if !n.is_empty() {
                                display_name = n.to_string();
                            }
                        }
                        if let Some(v) = val.get("version").and_then(|v| v.as_str()) {
                            version = v.to_string();
                        }
                    }
                }
            }
            if !found_fabric {
                for toml in ["META-INF/neoforge.mods.toml", "META-INF/mods.toml"] {
                    let mut read_ok = false;
                    let mut s = String::new();
                    if let Ok(mut entry) = zip.by_name(toml) {
                        read_ok = entry.read_to_string(&mut s).is_ok();
                    }
                    if read_ok {
                        if let Some(n) = parse_toml_field(&s, "displayName") {
                            if !n.is_empty() {
                                display_name = n;
                            }
                        }
                        if let Some(v) = parse_toml_field(&s, "version") {
                            if v != "${file.jarVersion}" {
                                version = v;
                            }
                        }
                        break;
                    }
                }
            }
        }
    }

    SimpleMod {
        filename,
        filepath: path.to_string_lossy().to_string(),
        display_name,
        version,
        size_str: format_size(size_bytes),
        is_disabled,
    }
}

#[tauri::command]
pub async fn list_instance_mods(mods_path: String) -> Vec<SimpleMod> {
    tauri::async_runtime::spawn_blocking(move || {
        let dir = PathBuf::from(&mods_path);
        if !dir.is_dir() {
            return Vec::new();
        }
        let mut mods = Vec::new();
        if let Ok(entries) = fs::read_dir(&dir) {
            for e in entries.flatten() {
                let p = e.path();
                if !p.is_file() {
                    continue;
                }
                let low = p
                    .file_name()
                    .map(|s| s.to_string_lossy().to_lowercase())
                    .unwrap_or_default();
                if low.ends_with(".jar") || low.ends_with(".jar.disabled") {
                    mods.push(read_simple_mod(&p));
                }
            }
        }
        mods.sort_by(|a, b| a.display_name.to_lowercase().cmp(&b.display_name.to_lowercase()));
        mods
    })
    .await
    .unwrap_or_default()
}

#[tauri::command]
pub async fn toggle_mod_disabled(file_path: String) -> Result<SimpleMod, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let p = PathBuf::from(&file_path);
        if !p.exists() {
            return Err("El archivo no existe.".to_string());
        }
        let name = p
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .ok_or("Nombre inválido.")?;
        let parent = p.parent().ok_or("Directorio inválido.")?;
        let new_name = if name.to_lowercase().ends_with(".disabled") {
            name[..name.len() - ".disabled".len()].to_string()
        } else {
            format!("{name}.disabled")
        };
        let dest = parent.join(new_name);
        fs::rename(&p, &dest).map_err(|e| format!("Error al renombrar mod: {e}"))?;
        Ok(read_simple_mod(&dest))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn delete_mod_file(file_path: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let p = PathBuf::from(&file_path);
        if !p.exists() {
            return Err("El archivo no existe.".to_string());
        }
        fs::remove_file(&p).map_err(|e| format!("Error al eliminar mod: {e}"))
    })
    .await
    .map_err(|e| e.to_string())?
}
