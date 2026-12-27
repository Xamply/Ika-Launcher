use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Instant, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, State};
use zip::ZipArchive;

use crate::{instances, new_hidden_command, new_hidden_command_str, normalize_key, AppState, RunningGame};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JavaInstallation {
    pub path: String,
    pub vendor: String,
    pub version: String,
    pub major: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogFile {
    pub name: String,
    pub path: String,
    pub kind: String,
    pub size_bytes: u64,
    pub modified: u64,
}

fn parse_major_version(ver: &str) -> u32 {
    let v = ver.trim().trim_matches('"');
    if let Some(rest) = v.strip_prefix("1.") {
        rest.split(|c: char| !c.is_ascii_digit())
            .next()
            .and_then(|n| n.parse::<u32>().ok())
            .unwrap_or(8)
    } else {
        v.split(|c: char| !c.is_ascii_digit())
            .find(|s| !s.is_empty())
            .and_then(|n| n.parse::<u32>().ok())
            .unwrap_or(17)
    }
}

pub fn parse_java_release_text(text: &str) -> Option<(String, String, u32)> {
    let mut version: Option<String> = None;
    let mut vendor: Option<String> = None;
    for line in text.lines() {
        if let Some((k, v)) = line.split_once('=') {
            let val = v.trim().trim_matches('"');
            match k.trim() {
                "JAVA_RUNTIME_VERSION" if !val.is_empty() => version = Some(val.to_string()),
                "JAVA_VERSION" if version.is_none() && !val.is_empty() => {
                    version = Some(val.to_string())
                }
                "IMPLEMENTOR" if !val.is_empty() => vendor = Some(val.to_string()),
                _ => {}
            }
        }
    }
    let ver = version?;
    let major = parse_major_version(&ver);
    Some((
        vendor.unwrap_or_else(|| "Java".to_string()),
        ver,
        major,
    ))
}

fn inspect_java_home(home: &Path) -> Option<JavaInstallation> {
    let bin = home.join("bin");
    let exe = if bin.join("java.exe").exists() {
        bin.join("java.exe")
    } else if bin.join("javaw.exe").exists() {
        bin.join("javaw.exe")
    } else {
        return None;
    };

    let release_path = home.join("release");
    if let Ok(text) = fs::read_to_string(&release_path) {
        if let Some((vendor, version, major)) = parse_java_release_text(&text) {
            return Some(JavaInstallation {
                path: exe.to_string_lossy().to_string(),
                vendor,
                version,
                major,
            });
        }
    }

    let folder = home
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "Java".to_string());
    let major = parse_major_version(&folder);
    Some(JavaInstallation {
        path: exe.to_string_lossy().to_string(),
        vendor: "Java".to_string(),
        version: folder,
        major,
    })
}

fn discover_java_sync() -> Vec<JavaInstallation> {
    let mut installs = Vec::new();
    let mut seen = HashSet::new();

    let mut search_roots = vec![
        PathBuf::from(r"C:\Program Files\Eclipse Adoptium"),
        PathBuf::from(r"C:\Program Files\Java"),
        PathBuf::from(r"C:\Program Files\Zulu"),
        PathBuf::from(r"C:\Program Files\Semeru"),
    ];
    for (_, root) in crate::launcher_roots() {
        search_roots.push(root.join("java"));
    }

    for base in search_roots {
        if let Ok(entries) = fs::read_dir(&base) {
            for e in entries.flatten() {
                let p = e.path();
                if p.is_dir() {
                    if let Some(info) = inspect_java_home(&p) {
                        let key = fs::canonicalize(&info.path)
                            .unwrap_or_else(|_| PathBuf::from(&info.path))
                            .to_string_lossy()
                            .to_lowercase();
                        if seen.insert(key) {
                            installs.push(info);
                        }
                    }
                }
            }
        }
    }

    installs.sort_by(|a, b| b.major.cmp(&a.major).then_with(|| a.vendor.cmp(&b.vendor)));
    installs
}

#[tauri::command]
pub async fn list_java_installations() -> Vec<JavaInstallation> {
    tauri::async_runtime::spawn_blocking(discover_java_sync)
        .await
        .unwrap_or_default()
}

#[tauri::command]
pub async fn pick_java_executable() -> Option<JavaInstallation> {
    tauri::async_runtime::spawn_blocking(|| {
        let picked = rfd::FileDialog::new()
            .add_filter("Java", &["exe"])
            .pick_file()?;
        let home = picked.parent()?.parent()?;
        inspect_java_home(home).or_else(|| {
            Some(JavaInstallation {
                path: picked.to_string_lossy().to_string(),
                vendor: "Java".to_string(),
                version: "Personalizado".to_string(),
                major: 17,
            })
        })
    })
    .await
    .ok()
    .flatten()
}

#[tauri::command]
pub async fn list_instance_logs(instance_path: String) -> Vec<LogFile> {
    tauri::async_runtime::spawn_blocking(move || {
        let mc_dir = instances::resolve_mc_dir(Path::new(&instance_path));
        let mut logs = Vec::new();
        for (sub, kind) in [("crash-reports", "crash"), ("logs", "log")] {
            let target = mc_dir.join(sub);
            if let Ok(entries) = fs::read_dir(&target) {
                for e in entries.flatten() {
                    let p = e.path();
                    if !p.is_file() {
                        continue;
                    }
                    let name = e.file_name().to_string_lossy().to_string();
                    if !(name.ends_with(".log") || name.ends_with(".txt")) {
                        continue;
                    }
                    let meta = e.metadata().ok();
                    let size_bytes = meta.as_ref().map(|m| m.len()).unwrap_or(0);
                    let modified = meta
                        .and_then(|m| m.modified().ok())
                        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                        .map(|d| d.as_secs())
                        .unwrap_or(0);
                    logs.push(LogFile {
                        name,
                        path: p.to_string_lossy().to_string(),
                        kind: kind.to_string(),
                        size_bytes,
                        modified,
                    });
                }
            }
        }
        logs.sort_by(|a, b| b.modified.cmp(&a.modified));
        logs
    })
    .await
    .unwrap_or_default()
}

#[tauri::command]
pub async fn read_instance_log(
    instance_path: String,
    file_path: String,
    tail_kb: Option<u64>,
) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let base = fs::canonicalize(PathBuf::from(&instance_path)).map_err(|e| e.to_string())?;
        let target = fs::canonicalize(PathBuf::from(&file_path)).map_err(|e| e.to_string())?;
        if !target.starts_with(&base) {
            return Err("Ese archivo no pertenece a la instancia".to_string());
        }
        let mut file = File::open(&target).map_err(|e| e.to_string())?;
        let len = file.metadata().map(|m| m.len()).unwrap_or(0);
        let max_bytes = tail_kb.unwrap_or(256).saturating_mul(1024);
        if len > max_bytes {
            let _ = file.seek(SeekFrom::Start(len - max_bytes));
        }
        let mut buf = Vec::new();
        file.read_to_end(&mut buf).map_err(|e| e.to_string())?;
        Ok(String::from_utf8_lossy(&buf).to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn get_running_instances(state: State<'_, AppState>) -> Result<Vec<String>, String> {
    let map = state.running_games.lock().map_err(|e| e.to_string())?;
    Ok(map.keys().cloned().collect())
}

#[tauri::command]
pub async fn stop_game(state: State<'_, AppState>, instance_path: String) -> Result<(), String> {
    let key = normalize_key(&instance_path);
    let pid = {
        let mut map = state.running_games.lock().map_err(|e| e.to_string())?;
        map.remove(&key).map(|g| g.pid)
    };
    if let Some(p) = pid {
        let _ = tauri::async_runtime::spawn_blocking(move || {
            let _ = new_hidden_command_str("taskkill")
                .args(["/PID", &p.to_string(), "/T", "/F"])
                .output();
        })
        .await;
    }
    Ok(())
}

// ============================================================================
// DIRECT MINECRAFT LAUNCH ENGINE (PrismLauncher meta format)
// ============================================================================

fn emit_progress(app: &AppHandle, instance: &str, stage: &str, message: &str) {
    let _ = app.emit(
        "mc-launch-progress",
        serde_json::json!({
            "instance": instance,
            "stage": stage,
            "message": message
        }),
    );
}

fn emit_log(app: &AppHandle, instance: &str, level: &str, text: &str) {
    let _ = app.emit(
        "mc-game-log",
        serde_json::json!({
            "instance": instance,
            "level": level,
            "text": text
        }),
    );
}

fn owner_launcher_root(instance_path: &Path) -> PathBuf {
    if let Some(instances_dir) = instance_path.parent() {
        if let Some(root) = instances_dir.parent() {
            if root.join("libraries").exists() || root.join("meta").exists() || root.join("assets").exists() {
                return root.to_path_buf();
            }
        }
    }
    crate::app_data_dir()
}

pub fn maven_coord_to_path(coord: &str) -> Option<String> {
    let (coord_no_ext, ext) = match coord.split_once('@') {
        Some((c, e)) => (c, e),
        None => (coord, "jar"),
    };
    let parts: Vec<&str> = coord_no_ext.split(':').collect();
    if parts.len() < 3 {
        return None;
    }
    let group_path = parts[0].replace('.', "/");
    let artifact = parts[1];
    let version = parts[2];
    let classifier = parts.get(3).copied();
    let filename = match classifier {
        Some(c) if !c.is_empty() => format!("{artifact}-{version}-{c}.{ext}"),
        _ => format!("{artifact}-{version}.{ext}"),
    };
    Some(format!("{group_path}/{artifact}/{version}/{filename}"))
}

fn maven_dedup_key(coord: &str) -> String {
    let coord_no_ext = coord.split('@').next().unwrap_or(coord);
    let parts: Vec<&str> = coord_no_ext.split(':').collect();
    if parts.len() >= 4 {
        format!("{}:{}:{}", parts[0], parts[1], parts[3])
    } else if parts.len() >= 2 {
        format!("{}:{}", parts[0], parts[1])
    } else {
        coord.to_string()
    }
}

pub fn rule_allows_windows_x64(lib: &Value) -> bool {
    let Some(rules) = lib.get("rules").and_then(|r| r.as_array()) else {
        return true;
    };
    if rules.is_empty() {
        return true;
    }
    let mut allowed = false;
    for rule in rules {
        let action = rule.get("action").and_then(|a| a.as_str()).unwrap_or("allow");
        let matches = match rule.get("os").and_then(|o| o.as_object()) {
            None => true,
            Some(os) => {
                let name = os.get("name").and_then(|n| n.as_str()).unwrap_or("");
                let arch = os.get("arch").and_then(|a| a.as_str()).unwrap_or("");
                let name_ok = name.is_empty()
                    || name == "windows"
                    || (name == "windows-x86_64");
                let arch_ok = arch.is_empty() || arch == "x64" || arch == "x86_64" || arch == "amd64";
                name_ok && arch_ok
            }
        };
        if matches {
            allowed = action == "allow";
        }
    }
    allowed
}

fn is_non_win_x64_native_name(name: &str) -> bool {
    let low = name.to_lowercase();
    if low.contains("natives-linux")
        || low.contains("natives-macos")
        || low.contains("natives-osx")
        || low.contains("natives-windows-arm64")
        || low.contains("natives-windows-x86")
    {
        return true;
    }
    false
}

fn fetch_meta_component(uid: &str, version: &str, owner_root: &Path) -> Result<Value, String> {
    let rel = format!("meta/{uid}/{version}.json");
    let mut candidates = vec![owner_root.join(&rel)];
    for (_, root) in crate::launcher_roots() {
        candidates.push(root.join(&rel));
    }
    for c in &candidates {
        if c.exists() {
            if let Ok(text) = fs::read_to_string(c) {
                if let Ok(val) = serde_json::from_str::<Value>(&text) {
                    return Ok(val);
                }
            }
        }
    }
    let url = format!("https://meta.prismlauncher.org/v1/{uid}/{version}.json");
    let dest = crate::app_data_dir().join(&rel);
    crate::run_curl_download(&url, &dest)?;
    let text = fs::read_to_string(&dest).map_err(|e| e.to_string())?;
    serde_json::from_str::<Value>(&text).map_err(|e| format!("JSON inválido de {uid} {version}: {e}"))
}

fn resolve_components(
    instance_path: &Path,
    owner_root: &Path,
) -> Result<Vec<Value>, String> {
    let pack_path = instance_path.join("mmc-pack.json");
    let text = fs::read_to_string(&pack_path)
        .map_err(|e| format!("No se pudo leer mmc-pack.json: {e}"))?;
    let pack: Value = serde_json::from_str(&text)
        .map_err(|e| format!("mmc-pack.json inválido: {e}"))?;
    let raw_comps = pack
        .get("components")
        .and_then(|c| c.as_array())
        .ok_or("mmc-pack.json no tiene 'components'")?;

    let mut queue: Vec<(String, String)> = Vec::new();
    let mut explicit_uids: HashSet<String> = HashSet::new();
    for c in raw_comps {
        let uid = c.get("uid").and_then(|u| u.as_str()).unwrap_or("").to_string();
        let ver = c.get("version").and_then(|v| v.as_str()).unwrap_or("").to_string();
        if !uid.is_empty() && !ver.is_empty() {
            explicit_uids.insert(uid.clone());
            queue.push((uid, ver));
        }
    }

    let mut loaded: HashMap<String, Value> = HashMap::new();
    let mut idx = 0;
    while idx < queue.len() {
        let (uid, ver) = queue[idx].clone();
        idx += 1;
        if loaded.contains_key(&uid) {
            continue;
        }
        let meta = fetch_meta_component(&uid, &ver, owner_root)?;
        if let Some(reqs) = meta.get("requires").and_then(|r| r.as_array()) {
            for r in reqs {
                let ruid = r.get("uid").and_then(|u| u.as_str()).unwrap_or("");
                if ruid.is_empty() || loaded.contains_key(ruid) || explicit_uids.contains(ruid) {
                    continue;
                }
                let rver = r
                    .get("equals")
                    .or_else(|| r.get("suggests"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                if !rver.is_empty() {
                    queue.push((ruid.to_string(), rver.to_string()));
                }
            }
        }
        loaded.insert(uid, meta);
    }

    let mut comps: Vec<Value> = loaded.into_values().collect();
    comps.sort_by_key(|c| c.get("order").and_then(|o| o.as_i64()).unwrap_or(0));
    Ok(comps)
}

fn find_existing_library(rel: &str, owner_root: &Path) -> Option<PathBuf> {
    let mut roots = vec![owner_root.join("libraries")];
    for (_, root) in crate::launcher_roots() {
        roots.push(root.join("libraries"));
    }
    if let Some(mc) = crate::minecraft_root() {
        roots.push(mc.join("libraries"));
    }
    for base in roots {
        let p = base.join(rel);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

fn ensure_artifact(
    lib: &Value,
    default_repo: &str,
    owner_root: &Path,
    download_root: &Path,
) -> Result<Option<PathBuf>, String> {
    let name = lib.get("name").and_then(|n| n.as_str()).unwrap_or("");
    let artifact = lib.pointer("/downloads/artifact");

    let rel = artifact
        .and_then(|a| a.get("path"))
        .and_then(|p| p.as_str())
        .map(|s| s.to_string())
        .or_else(|| maven_coord_to_path(name));
    let Some(rel) = rel else {
        return Ok(None);
    };

    if let Some(existing) = find_existing_library(&rel, owner_root) {
        return Ok(Some(existing));
    }

    let url = artifact
        .and_then(|a| a.get("url"))
        .and_then(|u| u.as_str())
        .filter(|u| !u.is_empty())
        .map(|s| s.to_string())
        .unwrap_or_else(|| {
            let repo = lib
                .get("url")
                .and_then(|u| u.as_str())
                .unwrap_or(default_repo);
            let base = repo.trim_end_matches('/');
            format!("{base}/{rel}")
        });

    let dest = download_root.join("libraries").join(&rel);
    crate::run_curl_download(&url, &dest)?;
    Ok(Some(dest))
}

fn extract_natives_from_jar(jar_path: &Path, natives_dir: &Path) {
    let Ok(file) = File::open(jar_path) else {
        return;
    };
    let Ok(mut zip) = ZipArchive::new(file) else {
        return;
    };
    let _ = fs::create_dir_all(natives_dir);
    for i in 0..zip.len() {
        let Ok(mut entry) = zip.by_index(i) else {
            continue;
        };
        let name = entry.name().to_string();
        if entry.is_dir() || name.starts_with("META-INF/") {
            continue;
        }
        let low = name.to_lowercase();
        if !(low.ends_with(".dll") || low.ends_with(".so") || low.ends_with(".dylib")) {
            continue;
        }
        let Some(fname) = Path::new(&name).file_name() else {
            continue;
        };
        let out_path = natives_dir.join(fname);
        if out_path.exists() {
            continue;
        }
        if let Ok(mut out) = File::create(&out_path) {
            let _ = std::io::copy(&mut entry, &mut out);
        }
    }
}

fn find_assets_root(owner_root: &Path, asset_index_id: &str) -> PathBuf {
    let idx_rel = format!("assets/indexes/{asset_index_id}.json");
    let mut roots = vec![owner_root.to_path_buf()];
    for (_, r) in crate::launcher_roots() {
        roots.push(r);
    }
    if let Some(mc) = crate::minecraft_root() {
        roots.push(mc);
    }
    for r in roots {
        if r.join(&idx_rel).is_file() && r.join("assets").join("objects").is_dir() {
            return r.join("assets");
        }
    }
    owner_root.join("assets")
}

fn download_missing_assets(
    app: &AppHandle,
    instance: &str,
    assets_root: &Path,
    idx_file: &Path,
) {
    let Ok(text) = fs::read_to_string(idx_file) else {
        return;
    };
    let Ok(val) = serde_json::from_str::<Value>(&text) else {
        return;
    };
    let Some(objects) = val.get("objects").and_then(|v| v.as_object()) else {
        return;
    };
    let objects_dir = assets_root.join("objects");
    let missing: Vec<String> = objects
        .values()
        .filter_map(|v| v.get("hash").and_then(|h| h.as_str()))
        .filter(|hash| hash.len() >= 2)
        .filter(|hash| !objects_dir.join(&hash[0..2]).join(hash).exists())
        .map(|s| s.to_string())
        .collect();
    if missing.is_empty() {
        return;
    }
    let total = missing.len();
    emit_progress(
        app,
        instance,
        "assets",
        &format!("Descargando {total} assets de Minecraft..."),
    );
    for (i, hash) in missing.iter().enumerate() {
        if i > 0 && i % 25 == 0 {
            emit_progress(
                app,
                instance,
                "assets",
                &format!("Descargando assets ({i}/{total})..."),
            );
        }
        let prefix = &hash[0..2];
        let dest = objects_dir.join(prefix).join(hash);
        let url = format!("https://resources.download.minecraft.net/{prefix}/{hash}");
        let _ = crate::run_curl_download(&url, &dest);
    }
}

fn pick_java_executable_for_launch(
    cfg: &HashMap<String, String>,
    compat_majors: &[u32],
) -> Result<PathBuf, String> {
    if let Some(jp) = cfg.get("JavaPath").filter(|s| !s.trim().is_empty()) {
        let p = PathBuf::from(jp.trim());
        if p.exists() {
            // Prefer java.exe in same bin/ so we capture stdout/stderr logs cleanly
            if p.file_name()
                .and_then(|n| n.to_str())
                .map(|n| n.eq_ignore_ascii_case("javaw.exe"))
                .unwrap_or(false)
            {
                let console_java = p.with_file_name("java.exe");
                if console_java.exists() {
                    return Ok(console_java);
                }
            }
            return Ok(p);
        }
    }

    let installs = discover_java_sync();
    if installs.is_empty() {
        return Err("No se encontró ninguna instalación de Java.".to_string());
    }
    if !compat_majors.is_empty() {
        for wanted in compat_majors {
            if let Some(found) = installs.iter().find(|j| j.major == *wanted) {
                return Ok(PathBuf::from(&found.path));
            }
        }
        let min_req = *compat_majors.iter().min().unwrap_or(&17);
        if let Some(found) = installs
            .iter()
            .filter(|j| j.major >= min_req)
            .min_by_key(|j| j.major)
        {
            return Ok(PathBuf::from(&found.path));
        }
    }
    Ok(PathBuf::from(&installs[0].path))
}

#[tauri::command]
pub async fn launch_game(
    app: AppHandle,
    state: State<'_, AppState>,
    instance_path: String,
) -> Result<String, String> {
    let key = normalize_key(&instance_path);
    {
        let map = state.running_games.lock().map_err(|e| e.to_string())?;
        if map.contains_key(&key) {
            return Err("Esta instancia ya se está ejecutando.".to_string());
        }
    }

    let running_ref = state.running_games.clone();
    let app_for_task = app.clone();
    let inst_str = instance_path.clone();

    tauri::async_runtime::spawn_blocking(move || -> Result<String, String> {
        // Strict Mojang Client ID compliance: verify Microsoft/Minecraft Java ownership before launch
        let session = crate::auth::require_valid_launch_session()?;

        let inst_dir = PathBuf::from(&inst_str);
        if !inst_dir.exists() {
            return Err("No se encontró la instancia.".to_string());
        }
        let cfg = instances::parse_cfg(&inst_dir.join("instance.cfg"));
        let mc_dir = instances::resolve_mc_dir(&inst_dir);
        let _ = fs::create_dir_all(&mc_dir);
        let natives_dir = inst_dir.join("natives");
        let _ = fs::create_dir_all(&natives_dir);

        let owner_root = owner_launcher_root(&inst_dir);
        let download_root = if owner_root.join("libraries").exists() {
            owner_root.clone()
        } else {
            crate::app_data_dir()
        };

        let inst_name = cfg
            .get("name")
            .cloned()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                inst_dir
                    .file_name()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| "Minecraft".to_string())
            });

        emit_progress(&app_for_task, &inst_str, "meta", &format!("Resolviendo {inst_name}..."));
        let comps = resolve_components(&inst_dir, &owner_root)?;

        let mut main_class = "net.minecraft.client.main.Main".to_string();
        let mut mc_args_template = String::new();
        let mut tweakers: Vec<String> = Vec::new();
        let mut extra_jvm_args: Vec<String> = Vec::new();
        let mut compat_java_majors: Vec<u32> = Vec::new();
        let mut asset_index_id = "legacy".to_string();
        let mut asset_index_url: Option<String> = None;
        let mut mc_version = "1.20.1".to_string();
        let mut client_jar_val: Option<Value> = None;
        let mut all_libs: Vec<Value> = Vec::new();
        let mut all_maven_files: Vec<Value> = Vec::new();

        for c in &comps {
            if c.get("uid").and_then(|u| u.as_str()) == Some("net.minecraft") {
                if let Some(v) = c.get("version").and_then(|v| v.as_str()) {
                    mc_version = v.to_string();
                }
            }
            if let Some(mc) = c.get("mainClass").and_then(|v| v.as_str()) {
                main_class = mc.to_string();
            }
            if let Some(ma) = c.get("minecraftArguments").and_then(|v| v.as_str()) {
                mc_args_template = ma.to_string();
            }
            if let Some(tw) = c.get("+tweakers").and_then(|v| v.as_array()) {
                for t in tw {
                    if let Some(s) = t.as_str() {
                        tweakers.push(s.to_string());
                    }
                }
            }
            if let Some(ja) = c.get("+jvmArgs").and_then(|v| v.as_array()) {
                for a in ja {
                    if let Some(s) = a.as_str() {
                        extra_jvm_args.push(s.to_string());
                    }
                }
            }
            if let Some(cj) = c.get("compatibleJavaMajors").and_then(|v| v.as_array()) {
                for j in cj {
                    if let Some(n) = j.as_u64() {
                        compat_java_majors.push(n as u32);
                    }
                }
            }
            if let Some(ai) = c.get("assetIndex") {
                if let Some(id) = ai.get("id").and_then(|v| v.as_str()) {
                    asset_index_id = id.to_string();
                }
                if let Some(u) = ai.get("url").and_then(|v| v.as_str()) {
                    asset_index_url = Some(u.to_string());
                }
            }
            if let Some(mj) = c.get("mainJar") {
                client_jar_val = Some(mj.clone());
            }
            if let Some(libs) = c.get("libraries").and_then(|v| v.as_array()) {
                all_libs.extend(libs.iter().cloned());
            }
            if let Some(mf) = c.get("mavenFiles").and_then(|v| v.as_array()) {
                all_maven_files.extend(mf.iter().cloned());
            }
        }

        let java_exe = pick_java_executable_for_launch(&cfg, &compat_java_majors)?;
        emit_progress(&app_for_task, &inst_str, "libs", "Verificando librerías...");

        // Resolve classpath libraries (deduplicating by group:artifact[:classifier], last wins)
        let mut cp_order: Vec<String> = Vec::new();
        let mut cp_map: HashMap<String, PathBuf> = HashMap::new();
        for lib in &all_libs {
            if !rule_allows_windows_x64(lib) {
                continue;
            }
            let name = lib.get("name").and_then(|n| n.as_str()).unwrap_or("");
            if is_non_win_x64_native_name(name) {
                continue;
            }
            if let Some(jar_path) = ensure_artifact(lib, "https://libraries.minecraft.net/", &owner_root, &download_root)? {
                if name.to_lowercase().contains("natives-windows") {
                    extract_natives_from_jar(&jar_path, &natives_dir);
                }
                let dkey = maven_dedup_key(name);
                if !cp_map.contains_key(&dkey) {
                    cp_order.push(dkey.clone());
                }
                cp_map.insert(dkey, jar_path);
            }
            // Legacy natives-windows classifier
            if let Some(cls) = lib
                .pointer("/downloads/classifiers/natives-windows-64")
                .or_else(|| lib.pointer("/downloads/classifiers/natives-windows"))
            {
                if let (Some(rel), Some(url)) = (
                    cls.get("path").and_then(|p| p.as_str()),
                    cls.get("url").and_then(|u| u.as_str()),
                ) {
                    let nat_jar = if let Some(ex) = find_existing_library(rel, &owner_root) {
                        ex
                    } else {
                        let dest = download_root.join("libraries").join(rel);
                        crate::run_curl_download(url, &dest)?;
                        dest
                    };
                    extract_natives_from_jar(&nat_jar, &natives_dir);
                }
            }
        }

        // Ensure Minecraft client jar
        let mut client_jar_path: Option<PathBuf> = None;
        if let Some(mj) = &client_jar_val {
            client_jar_path = ensure_artifact(mj, "https://libraries.minecraft.net/", &owner_root, &download_root)?;
        }

        let is_forge_wrapper = main_class == "io.github.zekerzhayard.forgewrapper.installer.Main";
        let mut forge_installer_path: Option<PathBuf> = None;
        if is_forge_wrapper {
            for mf in &all_maven_files {
                let name = mf.get("name").and_then(|n| n.as_str()).unwrap_or("");
                if let Some(p) = ensure_artifact(mf, "https://maven.minecraftforge.net/", &owner_root, &download_root)? {
                    if name.contains(":installer") {
                        forge_installer_path = Some(p);
                    }
                }
            }
        }

        if let Some(ref cjar) = client_jar_path {
            if !is_forge_wrapper {
                cp_order.push("__minecraft_client__".to_string());
                cp_map.insert("__minecraft_client__".to_string(), cjar.clone());
            }
        }

        let cp_str = cp_order
            .iter()
            .filter_map(|k| cp_map.get(k))
            .map(|p| p.to_string_lossy().to_string())
            .collect::<Vec<_>>()
            .join(";");

        // Assets
        let assets_root = find_assets_root(&owner_root, &asset_index_id);
        let idx_file = assets_root.join("indexes").join(format!("{asset_index_id}.json"));
        let downloaded_idx = if !idx_file.exists() {
            if let Some(url) = asset_index_url {
                emit_progress(&app_for_task, &inst_str, "assets", "Descargando índice de assets...");
                crate::run_curl_download(&url, &idx_file).is_ok()
            } else {
                false
            }
        } else {
            false
        };
        if downloaded_idx || !assets_root.join("objects").is_dir() {
            download_missing_assets(&app_for_task, &inst_str, &assets_root, &idx_file);
        }

        // Build JVM args
        let max_mem = cfg
            .get("MaxMemAlloc")
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(4096);
        let min_mem = cfg
            .get("MinMemAlloc")
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(512)
            .min(max_mem);

        let mut args: Vec<String> = vec![
            format!("-Xms{min_mem}m"),
            format!("-Xmx{max_mem}m"),
            format!("-Djava.library.path={}", natives_dir.to_string_lossy()),
            "-Dminecraft.launcher.brand=IkaLauncher".to_string(),
            "-Dminecraft.launcher.version=0.1.0".to_string(),
        ];

        if is_forge_wrapper {
            let libs_dir = download_root.join("libraries");
            args.push(format!("-Dforgewrapper.librariesDir={}", libs_dir.to_string_lossy()));
            if let Some(ref inst_jar) = forge_installer_path {
                args.push(format!("-Dforgewrapper.installer={}", inst_jar.to_string_lossy()));
            }
            if let Some(ref cjar) = client_jar_path {
                args.push(format!("-Dforgewrapper.minecraft={}", cjar.to_string_lossy()));
            }
        }

        for a in extra_jvm_args {
            args.push(a);
        }
        if let Some(custom_jvm) = cfg.get("JvmArgs") {
            for tok in custom_jvm.split_whitespace() {
                if !tok.is_empty() {
                    args.push(tok.to_string());
                }
            }
        }

        args.push("-cp".to_string());
        args.push(cp_str);
        args.push(main_class);

        let default_tmpl = "--username ${auth_player_name} --version ${version_name} --gameDir ${game_directory} --assetsDir ${assets_root} --assetIndex ${assets_index_name} --uuid ${auth_uuid} --accessToken ${auth_access_token} --userType ${user_type} --versionType ${version_type}";
        let tmpl = if mc_args_template.trim().is_empty() {
            default_tmpl
        } else {
            mc_args_template.as_str()
        };

        for tok in tmpl.split_whitespace() {
            let replaced = tok
                .replace("${auth_player_name}", &session.username)
                .replace("${version_name}", &mc_version)
                .replace("${game_directory}", &mc_dir.to_string_lossy())
                .replace("${assets_root}", &assets_root.to_string_lossy())
                .replace("${assets_index_name}", &asset_index_id)
                .replace("${auth_uuid}", &session.uuid)
                .replace("${auth_access_token}", &session.access_token)
                .replace("${user_type}", "msa")
                .replace("${version_type}", "release")
                .replace("${user_properties}", "{}")
                .replace("${natives_directory}", &natives_dir.to_string_lossy())
                .replace("${launcher_name}", "IkaLauncher")
                .replace("${launcher_version}", "0.1.0");
            args.push(replaced);
        }

        for tw in tweakers {
            args.push("--tweakClass".to_string());
            args.push(tw);
        }

        emit_progress(&app_for_task, &inst_str, "launch", &format!("Iniciando {inst_name} con Java..."));
        emit_log(
            &app_for_task,
            &inst_str,
            "SYS",
            &format!("Java: {}", java_exe.display()),
        );

        let mut child = new_hidden_command(&java_exe)
            .args(&args)
            .current_dir(&mc_dir)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("No se pudo iniciar Java: {e}"))?;

        let pid = child.id();
        if let Ok(mut map) = running_ref.lock() {
            map.insert(
                key.clone(),
                RunningGame {
                    pid,
                    started_at: Instant::now(),
                },
            );
        }

        emit_progress(&app_for_task, &inst_str, "done", "Juego en ejecución");

        if let Some(stdout) = child.stdout.take() {
            let app_out = app_for_task.clone();
            let inst_out = inst_str.clone();
            std::thread::spawn(move || {
                let reader = BufReader::new(stdout);
                for line in reader.lines().flatten() {
                    let level = if line.contains("/ERROR") || line.contains("FATAL") || line.contains("Exception") {
                        "ERROR"
                    } else if line.contains("/WARN") {
                        "WARN"
                    } else {
                        "INFO"
                    };
                    emit_log(&app_out, &inst_out, level, &line);
                }
            });
        }

        if let Some(stderr) = child.stderr.take() {
            let app_err = app_for_task.clone();
            let inst_err = inst_str.clone();
            std::thread::spawn(move || {
                let reader = BufReader::new(stderr);
                for line in reader.lines().flatten() {
                    emit_log(&app_err, &inst_err, "ERROR", &line);
                }
            });
        }

        let app_exit = app_for_task.clone();
        let inst_exit = inst_str.clone();
        let running_exit = running_ref.clone();
        std::thread::spawn(move || {
            let status = child.wait().ok();
            let code = status.and_then(|s| s.code()).unwrap_or(0);
            if let Ok(mut map) = running_exit.lock() {
                map.remove(&key);
            }
            let _ = app_exit.emit(
                "mc-game-exit",
                serde_json::json!({
                    "instance": inst_exit,
                    "code": code,
                    "crashed": code != 0
                }),
            );
        });

        Ok(format!("{inst_name} iniciado (PID {pid})"))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_maven_coord_to_path() {
        assert_eq!(
            maven_coord_to_path("com.mojang:minecraft:1.20.1:client").as_deref(),
            Some("com/mojang/minecraft/1.20.1/minecraft-1.20.1-client.jar")
        );
        assert_eq!(
            maven_coord_to_path("org.lwjgl:lwjgl:3.3.3:natives-windows").as_deref(),
            Some("org/lwjgl/lwjgl/3.3.3/lwjgl-3.3.3-natives-windows.jar")
        );
        assert_eq!(
            maven_coord_to_path("net.sf.jopt-simple:jopt-simple:5.0.4").as_deref(),
            Some("net/sf/jopt-simple/jopt-simple/5.0.4/jopt-simple-5.0.4.jar")
        );
    }

    #[test]
    fn test_rule_allows_windows_x64() {
        let win: Value = serde_json::from_str(r#"{"rules":[{"action":"allow","os":{"name":"windows"}}]}"#).unwrap();
        let linux: Value = serde_json::from_str(r#"{"rules":[{"action":"allow","os":{"name":"linux"}}]}"#).unwrap();
        let osx: Value = serde_json::from_str(r#"{"rules":[{"action":"allow","os":{"name":"osx"}}]}"#).unwrap();
        let arm: Value = serde_json::from_str(r#"{"rules":[{"action":"allow","os":{"name":"windows","arch":"arm64"}}]}"#).unwrap();
        let x86: Value = serde_json::from_str(r#"{"rules":[{"action":"allow","os":{"name":"windows","arch":"x86"}}]}"#).unwrap();
        assert!(rule_allows_windows_x64(&win));
        assert!(!rule_allows_windows_x64(&linux));
        assert!(!rule_allows_windows_x64(&osx));
        assert!(!rule_allows_windows_x64(&arm));
        assert!(!rule_allows_windows_x64(&x86));
    }

    #[test]
    fn test_parse_java_release_text() {
        let j8 = parse_java_release_text("IMPLEMENTOR=\"Azul Systems, Inc.\"\nJAVA_VERSION=\"1.8.0_504\"\n");
        assert_eq!(j8, Some(("Azul Systems, Inc.".to_string(), "1.8.0_504".to_string(), 8)));
        let j17 = parse_java_release_text("IMPLEMENTOR=\"Eclipse Adoptium\"\nJAVA_RUNTIME_VERSION=\"17.0.20+8\"\n");
        assert_eq!(j17, Some(("Eclipse Adoptium".to_string(), "17.0.20+8".to_string(), 17)));
        let j21 = parse_java_release_text("JAVA_VERSION=\"21.0.10\"\n");
        assert_eq!(j21, Some(("Java".to_string(), "21.0.10".to_string(), 21)));
    }
}
