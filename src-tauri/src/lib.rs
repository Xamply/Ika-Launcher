use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Instant;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

pub mod auth;
pub mod instances;
pub mod mc;
pub mod mods;
pub mod versions;

#[cfg(target_os = "windows")]
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone)]
pub struct RunningGame {
    pub pid: u32,
    pub started_at: Instant,
}

#[derive(Default)]
pub struct AppState {
    pub running_games: Arc<Mutex<HashMap<String, RunningGame>>>,
    pub auth_cancel: Arc<AtomicBool>,
}

pub fn new_hidden_command(program: &Path) -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new(program);
    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

pub fn new_hidden_command_str(program: &str) -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new(program);
    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

pub fn app_data_dir() -> PathBuf {
    let base = dirs::data_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| PathBuf::from("."));
    let dir = base.join("IkaLauncher");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn cache_dir() -> PathBuf {
    let dir = app_data_dir().join("cache");
    let _ = fs::create_dir_all(&dir);
    dir
}

/// Ordered launcher roots to discover instances and reuse cached libraries/assets/meta.
pub fn launcher_roots() -> Vec<(&'static str, PathBuf)> {
    let mut roots = Vec::new();
    if let Some(data) = dirs::data_dir() {
        roots.push(("IkaLauncher", data.join("IkaLauncher")));
        roots.push(("PrismLauncher", data.join("PrismLauncher")));
    }
    roots
}

pub fn minecraft_root() -> Option<PathBuf> {
    dirs::data_dir().map(|d| d.join(".minecraft"))
}

pub fn normalize_key(p: &str) -> String {
    p.replace('\\', "/").trim_end_matches('/').to_lowercase()
}

fn split_status_body(raw: &str) -> (u16, String) {
    if let Some((body, code_str)) = raw.rsplit_once('\n') {
        if let Ok(code) = code_str.trim().parse::<u16>() {
            return (code, body.to_string());
        }
    }
    (0, raw.to_string())
}

pub fn run_curl_download(url: &str, dest: &Path) -> Result<(), String> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("No se pudo crear directorio: {e}"))?;
    }
    let tmp = dest.with_extension(format!(
        "{}.tmp",
        dest.extension()
            .and_then(|e| e.to_str())
            .unwrap_or("part")
    ));
    let output = new_hidden_command_str("curl.exe")
        .args([
            "-s",
            "-L",
            "-f",
            "--max-time",
            "120",
            "-A",
            "IkaLauncher/0.1 (Windows)",
            "-o",
            &tmp.to_string_lossy(),
            url,
        ])
        .output()
        .map_err(|e| format!("Error ejecutando curl.exe: {e}"))?;
    if !output.status.success() {
        let _ = fs::remove_file(&tmp);
        let err = String::from_utf8_lossy(&output.stderr);
        return Err(format!("Descarga fallida ({url}): {err}"));
    }
    fs::rename(&tmp, dest).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("No se pudo guardar {}: {e}", dest.display())
    })
}

/// HTTPS GET via curl.exe. When `bearer` is provided, passes the header via stdin (`-K -`)
/// so tokens never appear on the Windows process command line.
pub fn run_curl_get_text(url: &str, bearer: Option<&str>) -> Result<(u16, String), String> {
    let mut cmd = new_hidden_command_str("curl.exe");
    cmd.args([
        "-s",
        "-L",
        "--max-time",
        "30",
        "-A",
        "IkaLauncher/0.1 (Windows)",
        "-w",
        "\n%{http_code}",
    ]);

    let output = if let Some(tok) = bearer {
        cmd.args(["-K", "-", url])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("Error ejecutando curl.exe: {e}"))?;
        if let Some(mut stdin) = child.stdin.take() {
            let safe_tok = tok.replace(['\\', '"', '\r', '\n'], "");
            let _ = write!(stdin, "header = \"Authorization: Bearer {safe_tok}\"\n");
        }
        child
            .wait_with_output()
            .map_err(|e| format!("Error esperando curl.exe: {e}"))?
    } else {
        cmd.arg(url)
            .output()
            .map_err(|e| format!("Error ejecutando curl.exe: {e}"))?
    };

    if !output.status.success() && output.stdout.is_empty() {
        let err = String::from_utf8_lossy(&output.stderr);
        return Err(format!("Error de red ({url}): {err}"));
    }
    let raw = String::from_utf8_lossy(&output.stdout);
    Ok(split_status_body(&raw))
}

/// HTTPS POST via curl.exe, passing body via stdin (`--data-binary @-`) so secrets/tokens
/// never appear on the Windows process command line.
pub fn run_curl_post(url: &str, content_type: &str, body: &str) -> Result<(u16, String), String> {
    let mut child = new_hidden_command_str("curl.exe")
        .args([
            "-s",
            "-L",
            "--max-time",
            "30",
            "-A",
            "IkaLauncher/0.1 (Windows)",
            "-X",
            "POST",
            "-H",
            &format!("Content-Type: {content_type}"),
            "-H",
            "Accept: application/json",
            "--data-binary",
            "@-",
            "-w",
            "\n%{http_code}",
            url,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Error ejecutando curl.exe: {e}"))?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(body.as_bytes())
            .map_err(|e| format!("Error enviando datos: {e}"))?;
    }

    let output = child
        .wait_with_output()
        .map_err(|e| format!("Error esperando curl.exe: {e}"))?;
    if !output.status.success() && output.stdout.is_empty() {
        let err = String::from_utf8_lossy(&output.stderr);
        return Err(format!("Error de red ({url}): {err}"));
    }
    let raw = String::from_utf8_lossy(&output.stdout);
    Ok(split_status_body(&raw))
}

#[tauri::command]
async fn open_path(path: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        open::that(&path).map_err(|e| format!("No se pudo abrir '{path}': {e}"))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .manage(AppState::default())
        .invoke_handler(tauri::generate_handler![
            open_path,
            instances::get_all_instances,
            instances::get_instance_details,
            instances::create_new_instance,
            instances::update_instance,
            instances::rename_instance,
            instances::duplicate_instance,
            instances::trash_instance,
            versions::fetch_mc_versions,
            versions::fetch_loader_versions,
            mods::list_instance_mods,
            mods::toggle_mod_disabled,
            mods::delete_mod_file,
            auth::get_auth_state,
            auth::set_msa_client_id,
            auth::msa_login_browser,
            auth::msa_cancel_login,
            auth::msa_start_device_code,
            auth::msa_poll_device_code,
            auth::msa_refresh_session,
            auth::msa_logout,
            mc::list_java_installations,
            mc::pick_java_executable,
            mc::list_instance_logs,
            mc::read_instance_log,
            mc::launch_game,
            mc::stop_game,
            mc::get_running_instances,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Ika Launcher");
}
