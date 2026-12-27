use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstanceSummary {
    pub name: String,
    pub folder_name: String,
    pub source: String,
    pub path: String,
    pub mc_dir: String,
    pub mods_path: String,
    pub mc_version: String,
    pub loader: String,
    pub loader_version: Option<String>,
    pub mod_count: usize,
    pub java_path: Option<String>,
    pub max_mem_mb: u64,
    pub jvm_args: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstanceChanges {
    pub name: Option<String>,
    pub max_mem_mb: Option<u64>,
    pub java_path: Option<String>,
    pub jvm_args: Option<String>,
}

pub fn resolve_mc_dir(instance_path: &Path) -> PathBuf {
    let dot_mc = instance_path.join(".minecraft");
    if dot_mc.exists() {
        return dot_mc;
    }
    let mc = instance_path.join("minecraft");
    if mc.exists() {
        return mc;
    }
    dot_mc
}

pub fn parse_cfg(path: &Path) -> HashMap<String, String> {
    let mut map = HashMap::new();
    if let Ok(text) = fs::read_to_string(path) {
        for line in text.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with('[') {
                continue;
            }
            if let Some((k, v)) = trimmed.split_once('=') {
                map.insert(k.trim().to_string(), v.trim().to_string());
            }
        }
    }
    map
}

pub fn write_cfg(path: &Path, map: &HashMap<String, String>) -> Result<(), String> {
    let mut lines: Vec<String> = map.iter().map(|(k, v)| format!("{k}={v}")).collect();
    lines.sort();
    fs::write(path, lines.join("\n") + "\n").map_err(|e| e.to_string())
}

pub fn parse_mmc_pack(instance_path: &Path) -> (String, String, Option<String>) {
    let pack_path = instance_path.join("mmc-pack.json");
    let mut mc_version = "1.20.1".to_string();
    let mut loader = "Vanilla".to_string();
    let mut loader_version: Option<String> = None;

    if let Ok(text) = fs::read_to_string(&pack_path) {
        if let Ok(val) = serde_json::from_str::<Value>(&text) {
            if let Some(components) = val.get("components").and_then(|c| c.as_array()) {
                for comp in components {
                    let uid = comp.get("uid").and_then(|u| u.as_str()).unwrap_or("");
                    let ver = comp.get("version").and_then(|v| v.as_str()).unwrap_or("");
                    match uid {
                        "net.minecraft" if !ver.is_empty() => mc_version = ver.to_string(),
                        "net.fabricmc.fabric-loader" => {
                            loader = "Fabric".to_string();
                            if !ver.is_empty() {
                                loader_version = Some(ver.to_string());
                            }
                        }
                        "net.neoforged" => {
                            loader = "NeoForge".to_string();
                            if !ver.is_empty() {
                                loader_version = Some(ver.to_string());
                            }
                        }
                        "net.minecraftforge" => {
                            loader = "Forge".to_string();
                            if !ver.is_empty() {
                                loader_version = Some(ver.to_string());
                            }
                        }
                        "org.quiltmc.quilt-loader" => {
                            loader = "Quilt".to_string();
                            if !ver.is_empty() {
                                loader_version = Some(ver.to_string());
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }
    (mc_version, loader, loader_version)
}

fn write_mmc_pack(
    instance_path: &Path,
    mc_version: &str,
    loader: &str,
    loader_version: Option<&str>,
) -> Result<(), String> {
    let mut components = vec![serde_json::json!({
        "uid": "net.minecraft",
        "version": mc_version,
        "important": true
    })];
    let loader_uid = match loader.to_lowercase().as_str() {
        "fabric" => Some("net.fabricmc.fabric-loader"),
        "neoforge" => Some("net.neoforged"),
        "forge" => Some("net.minecraftforge"),
        "quilt" => Some("org.quiltmc.quilt-loader"),
        _ => None,
    };
    if let Some(uid) = loader_uid {
        let mut comp = serde_json::json!({ "uid": uid });
        if let Some(v) = loader_version.filter(|s| !s.trim().is_empty()) {
            comp["version"] = serde_json::json!(v.trim());
        }
        components.push(comp);
    }
    let json = serde_json::json!({
        "formatVersion": 1,
        "components": components
    });
    fs::write(
        instance_path.join("mmc-pack.json"),
        serde_json::to_string_pretty(&json).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())
}

fn count_mods(mods_dir: &Path) -> usize {
    if !mods_dir.is_dir() {
        return 0;
    }
    fs::read_dir(mods_dir)
        .ok()
        .map(|rd| {
            rd.flatten()
                .filter(|e| {
                    let name = e.file_name().to_string_lossy().to_lowercase();
                    name.ends_with(".jar") || name.ends_with(".jar.disabled")
                })
                .count()
        })
        .unwrap_or(0)
}

pub fn load_instance_summary(dir: &Path, source: &str) -> Option<InstanceSummary> {
    if !dir.is_dir() {
        return None;
    }
    let folder_name = dir.file_name()?.to_string_lossy().to_string();
    if folder_name.starts_with('.') || folder_name.starts_with('_') {
        return None;
    }
    let cfg_path = dir.join("instance.cfg");
    let pack_path = dir.join("mmc-pack.json");
    if !cfg_path.exists() && !pack_path.exists() {
        return None;
    }
    let cfg = parse_cfg(&cfg_path);
    let (mc_version, loader, loader_version) = parse_mmc_pack(dir);
    let mc_dir = resolve_mc_dir(dir);
    let mods_dir = mc_dir.join("mods");
    let mod_count = count_mods(&mods_dir);
    let name = cfg
        .get("name")
        .cloned()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| folder_name.clone());
    let max_mem_mb = cfg
        .get("MaxMemAlloc")
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(4096);

    Some(InstanceSummary {
        name,
        folder_name,
        source: source.to_string(),
        path: dir.to_string_lossy().to_string(),
        mc_dir: mc_dir.to_string_lossy().to_string(),
        mods_path: mods_dir.to_string_lossy().to_string(),
        mc_version,
        loader,
        loader_version,
        mod_count,
        java_path: cfg.get("JavaPath").cloned().filter(|s| !s.is_empty()),
        max_mem_mb,
        jvm_args: cfg.get("JvmArgs").cloned().filter(|s| !s.is_empty()),
    })
}

pub fn detect_source_label(dir: &Path) -> &'static str {
    let low = dir.to_string_lossy().to_lowercase();
    if low.contains("prismlauncher") {
        "PrismLauncher"
    } else {
        "IkaLauncher"
    }
}

#[tauri::command]
pub async fn get_all_instances() -> Vec<InstanceSummary> {
    tauri::async_runtime::spawn_blocking(|| {
        let mut results = Vec::new();
        let mut seen = HashSet::new();
        for (source, root) in crate::launcher_roots() {
            let inst_root = root.join("instances");
            if !inst_root.is_dir() {
                continue;
            }
            if let Ok(entries) = fs::read_dir(&inst_root) {
                for entry in entries.flatten() {
                    let p = entry.path();
                    let canon = fs::canonicalize(&p)
                        .unwrap_or_else(|_| p.clone())
                        .to_string_lossy()
                        .to_lowercase();
                    if !seen.insert(canon) {
                        continue;
                    }
                    if let Some(inst) = load_instance_summary(&p, source) {
                        results.push(inst);
                    }
                }
            }
        }
        results.sort_by(|a, b| {
            a.source
                .cmp(&b.source)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        results
    })
    .await
    .unwrap_or_default()
}

#[tauri::command]
pub async fn get_instance_details(instance_path: String) -> Result<InstanceSummary, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let dir = PathBuf::from(&instance_path);
        let source = detect_source_label(&dir);
        load_instance_summary(&dir, source)
            .ok_or_else(|| "No se encontró la instancia".to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

fn sanitize_folder_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == ' ' || c == '-' || c == '_' || c == '.' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.');
    if trimmed.is_empty() {
        "Nueva Instancia".to_string()
    } else {
        trimmed.to_string()
    }
}

#[tauri::command]
pub async fn create_new_instance(
    name: String,
    mc_version: String,
    loader: String,
    loader_version: Option<String>,
    max_mem_mb: Option<u64>,
) -> Result<InstanceSummary, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let root = crate::app_data_dir().join("instances");
        fs::create_dir_all(&root).map_err(|e| e.to_string())?;
        let base_name = sanitize_folder_name(&name);
        let mut dir = root.join(&base_name);
        let mut counter = 2;
        while dir.exists() {
            dir = root.join(format!("{base_name} ({counter})"));
            counter += 1;
        }
        let mc_dir = dir.join(".minecraft");
        fs::create_dir_all(mc_dir.join("mods")).map_err(|e| e.to_string())?;
        fs::create_dir_all(mc_dir.join("resourcepacks")).map_err(|e| e.to_string())?;
        fs::create_dir_all(mc_dir.join("shaderpacks")).map_err(|e| e.to_string())?;

        let resolved_loader_ver = if loader.trim().eq_ignore_ascii_case("vanilla") {
            None
        } else if let Some(v) = loader_version.filter(|s| !s.trim().is_empty()) {
            Some(v.trim().to_string())
        } else {
            let available = crate::versions::fetch_loader_versions_sync(mc_version.trim(), &loader)?;
            let best = available
                .iter()
                .find(|v| v.recommended)
                .or_else(|| available.first())
                .ok_or_else(|| {
                    format!("{loader} no tiene versiones disponibles para Minecraft {mc_version}.")
                })?;
            Some(best.version.clone())
        };

        let mut cfg = HashMap::new();
        cfg.insert("InstanceType".to_string(), "OneSix".to_string());
        cfg.insert("name".to_string(), name);
        cfg.insert("IntendedVersion".to_string(), mc_version.trim().to_string());
        cfg.insert("IntendedLoader".to_string(), loader.trim().to_string());
        cfg.insert("OverrideMemory".to_string(), "true".to_string());
        cfg.insert("MinMemAlloc".to_string(), "512".to_string());
        cfg.insert(
            "MaxMemAlloc".to_string(),
            max_mem_mb.unwrap_or(4096).to_string(),
        );
        write_cfg(&dir.join("instance.cfg"), &cfg)?;
        write_mmc_pack(&dir, mc_version.trim(), &loader, resolved_loader_ver.as_deref())?;

        load_instance_summary(&dir, "IkaLauncher")
            .ok_or_else(|| "Error leyendo la instancia creada".to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn update_instance(
    instance_path: String,
    changes: InstanceChanges,
) -> Result<InstanceSummary, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let dir = PathBuf::from(&instance_path);
        if !dir.exists() {
            return Err("No se encontró la instancia".to_string());
        }
        let cfg_path = dir.join("instance.cfg");
        let mut cfg = parse_cfg(&cfg_path);

        if let Some(name) = changes.name.filter(|s| !s.trim().is_empty()) {
            cfg.insert("name".to_string(), name.trim().to_string());
        }
        if let Some(max_m) = changes.max_mem_mb {
            cfg.insert("MaxMemAlloc".to_string(), max_m.to_string());
            cfg.insert("OverrideMemory".to_string(), "true".to_string());
        }
        if let Some(jp) = changes.java_path {
            if jp.trim().is_empty() {
                cfg.remove("JavaPath");
                cfg.insert("OverrideJavaLocation".to_string(), "false".to_string());
            } else {
                cfg.insert("JavaPath".to_string(), jp.trim().to_string());
                cfg.insert("OverrideJavaLocation".to_string(), "true".to_string());
            }
        }
        if let Some(args) = changes.jvm_args {
            if args.trim().is_empty() {
                cfg.remove("JvmArgs");
                cfg.insert("OverrideJavaArgs".to_string(), "false".to_string());
            } else {
                cfg.insert("JvmArgs".to_string(), args.trim().to_string());
                cfg.insert("OverrideJavaArgs".to_string(), "true".to_string());
            }
        }
        write_cfg(&cfg_path, &cfg)?;

        let source = detect_source_label(&dir);
        load_instance_summary(&dir, source)
            .ok_or_else(|| "Error leyendo la instancia actualizada".to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn rename_instance(instance_path: String, new_name: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let dir = PathBuf::from(&instance_path);
        if !dir.exists() {
            return Err("No se encontró la instancia".to_string());
        }
        let cfg_path = dir.join("instance.cfg");
        let mut cfg = parse_cfg(&cfg_path);
        cfg.insert("name".to_string(), new_name.trim().to_string());
        write_cfg(&cfg_path, &cfg)?;
        Ok(dir.to_string_lossy().to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), String> {
    fs::create_dir_all(dst).map_err(|e| e.to_string())?;
    for entry in fs::read_dir(src).map_err(|e| e.to_string())?.flatten() {
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if from.is_dir() {
            copy_dir_recursive(&from, &to)?;
        } else {
            fs::copy(&from, &to).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn duplicate_instance(instance_path: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let src = PathBuf::from(&instance_path);
        if !src.exists() {
            return Err("No se encontró la instancia".to_string());
        }
        let parent = src.parent().ok_or("Directorio inválido")?;
        let base = src
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "Instancia".to_string());
        let mut dst = parent.join(format!("{base} (copia)"));
        let mut idx = 2;
        while dst.exists() {
            dst = parent.join(format!("{base} (copia {idx})"));
            idx += 1;
        }
        copy_dir_recursive(&src, &dst)?;
        let cfg_path = dst.join("instance.cfg");
        let mut cfg = parse_cfg(&cfg_path);
        let old_name = cfg.get("name").cloned().unwrap_or(base);
        cfg.insert("name".to_string(), format!("{old_name} (copia)"));
        let _ = write_cfg(&cfg_path, &cfg);
        Ok(dst.to_string_lossy().to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn trash_instance(instance_path: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let src = PathBuf::from(&instance_path);
        if !src.exists() {
            return Err("No se encontró la instancia".to_string());
        }
        let trash_dir = crate::app_data_dir().join("trash");
        fs::create_dir_all(&trash_dir).map_err(|e| e.to_string())?;
        let folder = src
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "instance".to_string());
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let dst = trash_dir.join(format!("{folder}_{stamp}"));
        if fs::rename(&src, &dst).is_err() {
            copy_dir_recursive(&src, &dst)?;
            fs::remove_dir_all(&src).map_err(|e| e.to_string())?;
        }
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}
