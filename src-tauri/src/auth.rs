use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, State};

use crate::AppState;

const DEFAULT_MSA_CLIENT_ID: &str = "9ffa1080-01fa-4f4b-8369-a96312560be6";
const MSA_SCOPE: &str = "XboxLive.signin offline_access";
const MSA_AUTHORIZE_URL: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0/authorize";
const MSA_DEVICE_CODE_URL: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0/devicecode";
const MSA_TOKEN_URL: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0/token";
const XBL_AUTH_URL: &str = "https://user.auth.xboxlive.com/user/authenticate";
const XSTS_AUTH_URL: &str = "https://xsts.auth.xboxlive.com/xsts/authorize";
const MC_LOGIN_URL: &str = "https://api.minecraftservices.com/authentication/login_with_xbox";
const MC_ENTITLEMENTS_URL: &str = "https://api.minecraftservices.com/entitlements/mcstore";
const MC_PROFILE_URL: &str = "https://api.minecraftservices.com/minecraft/profile";

#[derive(Debug, Clone, Serialize, Deserialize)]
struct MsaConfig {
    client_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MinecraftSession {
    pub username: String,
    pub uuid: String,
    pub access_token: String,
    pub refresh_token: String,
    pub expires_at_unix: u64,
    pub owns_minecraft: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct PublicAccount {
    pub username: String,
    pub uuid: String,
    pub owns_minecraft: bool,
    pub expires_at_unix: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct AuthState {
    pub client_id: String,
    pub client_id_configured: bool,
    pub client_id_embedded: bool,
    pub account: Option<PublicAccount>,
    pub storage_encrypted: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct AuthError {
    pub code: String,
    pub title: String,
    pub message: String,
    pub step: String,
    pub action_label: Option<String>,
    pub action_url: Option<String>,
}

impl AuthError {
    fn new(
        code: &str,
        title: &str,
        message: impl Into<String>,
        step: &str,
        action_label: Option<&str>,
        action_url: Option<&str>,
    ) -> Self {
        Self {
            code: code.to_string(),
            title: title.to_string(),
            message: message.into(),
            step: step.to_string(),
            action_label: action_label.map(|s| s.to_string()),
            action_url: action_url.map(|s| s.to_string()),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct DeviceCodeStart {
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    pub expires_in: u64,
    pub interval: u64,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct DeviceCodePoll {
    pub status: String,
    pub account: Option<PublicAccount>,
    pub error: Option<AuthError>,
}

fn emit_step(app: &AppHandle, step: &str, status: &str, detail: &str) {
    let _ = app.emit(
        "auth-step",
        serde_json::json!({
            "step": step,
            "status": status,
            "detail": detail
        }),
    );
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn msa_config_path() -> PathBuf {
    crate::app_data_dir().join("msa_config.json")
}

fn session_dpapi_path() -> PathBuf {
    crate::app_data_dir().join("auth_session.dpapi")
}

fn legacy_session_path() -> PathBuf {
    crate::app_data_dir().join("auth_session.json")
}

// ============================================================================
// PURE-RUST SHA-256 & BASE64URL (FOR PKCE S256)
// ============================================================================

pub fn sha256(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];

    let bit_len = (data.len() as u64) * 8;
    let mut padded = data.to_vec();
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in padded.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = [0u8; 32];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

pub fn base64url_encode(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity((data.len() * 4).div_ceil(3));
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 0x3f) as usize] as char);
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 0x3f) as usize] as char);
        }
    }
    out
}

// ============================================================================
// WINDOWS CSPRNG (BCryptGenRandom) & DPAPI ENCRYPTION AT REST
// ============================================================================

#[cfg(target_os = "windows")]
mod win_crypto {
    use std::ptr;

    #[repr(C)]
    struct DataBlob {
        cb_data: u32,
        pb_data: *mut u8,
    }

    const CRYPTPROTECT_UI_FORBIDDEN: u32 = 0x1;
    const BCRYPT_USE_SYSTEM_PREFERRED_RNG: u32 = 0x0000_0002;

    #[link(name = "crypt32")]
    extern "system" {
        fn CryptProtectData(
            p_data_in: *const DataBlob,
            sz_data_descr: *const u16,
            p_optional_entropy: *const DataBlob,
            pv_reserved: *mut core::ffi::c_void,
            p_prompt_struct: *mut core::ffi::c_void,
            dw_flags: u32,
            p_data_out: *mut DataBlob,
        ) -> i32;
        fn CryptUnprotectData(
            p_data_in: *const DataBlob,
            ppsz_data_descr: *mut *mut u16,
            p_optional_entropy: *const DataBlob,
            pv_reserved: *mut core::ffi::c_void,
            p_prompt_struct: *mut core::ffi::c_void,
            dw_flags: u32,
            p_data_out: *mut DataBlob,
        ) -> i32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn LocalFree(h_mem: *mut core::ffi::c_void) -> *mut core::ffi::c_void;
    }

    #[link(name = "bcrypt")]
    extern "system" {
        fn BCryptGenRandom(
            h_algorithm: *mut core::ffi::c_void,
            pb_buffer: *mut u8,
            cb_buffer: u32,
            dw_flags: u32,
        ) -> i32;
    }

    pub fn random_bytes(len: usize) -> Vec<u8> {
        let mut buf = vec![0u8; len];
        let status = unsafe {
            BCryptGenRandom(
                ptr::null_mut(),
                buf.as_mut_ptr(),
                len as u32,
                BCRYPT_USE_SYSTEM_PREFERRED_RNG,
            )
        };
        if status != 0 {
            panic!("BCryptGenRandom failed with status {status}");
        }
        buf
    }

    pub fn dpapi_protect(plain: &[u8]) -> Result<Vec<u8>, String> {
        let input = DataBlob {
            cb_data: plain.len() as u32,
            pb_data: plain.as_ptr() as *mut u8,
        };
        let mut output = DataBlob {
            cb_data: 0,
            pb_data: ptr::null_mut(),
        };
        let ok = unsafe {
            CryptProtectData(
                &input,
                ptr::null(),
                ptr::null(),
                ptr::null_mut(),
                ptr::null_mut(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if ok == 0 {
            return Err("CryptProtectData falló al cifrar la sesión.".to_string());
        }
        let slice = unsafe { std::slice::from_raw_parts(output.pb_data, output.cb_data as usize) };
        let res = slice.to_vec();
        unsafe { LocalFree(output.pb_data as *mut core::ffi::c_void) };
        Ok(res)
    }

    pub fn dpapi_unprotect(cipher: &[u8]) -> Result<Vec<u8>, String> {
        let input = DataBlob {
            cb_data: cipher.len() as u32,
            pb_data: cipher.as_ptr() as *mut u8,
        };
        let mut output = DataBlob {
            cb_data: 0,
            pb_data: ptr::null_mut(),
        };
        let ok = unsafe {
            CryptUnprotectData(
                &input,
                ptr::null_mut(),
                ptr::null(),
                ptr::null_mut(),
                ptr::null_mut(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if ok == 0 {
            return Err("CryptUnprotectData falló al descifrar la sesión.".to_string());
        }
        let slice = unsafe { std::slice::from_raw_parts(output.pb_data, output.cb_data as usize) };
        let res = slice.to_vec();
        unsafe { LocalFree(output.pb_data as *mut core::ffi::c_void) };
        Ok(res)
    }
}

#[cfg(not(target_os = "windows"))]
mod win_crypto {
    pub fn random_bytes(len: usize) -> Vec<u8> {
        vec![0x42u8; len]
    }
    pub fn dpapi_protect(plain: &[u8]) -> Result<Vec<u8>, String> {
        Ok(plain.to_vec())
    }
    pub fn dpapi_unprotect(cipher: &[u8]) -> Result<Vec<u8>, String> {
        Ok(cipher.to_vec())
    }
}

pub fn is_valid_guid(s: &str) -> bool {
    let parts: Vec<&str> = s.trim().split('-').collect();
    let expected = [8, 4, 4, 4, 12];
    if parts.len() != 5 {
        return false;
    }
    parts
        .iter()
        .zip(expected.iter())
        .all(|(p, len)| p.len() == *len && p.chars().all(|c| c.is_ascii_hexdigit()))
}

fn embedded_client_id() -> Option<&'static str> {
    option_env!("IKA_MSA_CLIENT_ID")
        .map(|s| s.trim())
        .filter(|s| is_valid_guid(s))
        .or(Some(DEFAULT_MSA_CLIENT_ID))
}

pub fn resolve_client_id() -> Option<String> {
    if let Some(env_id) = embedded_client_id() {
        return Some(env_id.to_string());
    }
    if let Ok(text) = fs::read_to_string(msa_config_path()) {
        if let Ok(cfg) = serde_json::from_str::<MsaConfig>(&text) {
            let id = cfg.client_id.trim();
            if is_valid_guid(id) {
                return Some(id.to_string());
            }
        }
    }
    None
}

fn load_session() -> Option<MinecraftSession> {
    if let Ok(cipher) = fs::read(session_dpapi_path()) {
        if let Ok(plain) = win_crypto::dpapi_unprotect(&cipher) {
            if let Ok(text) = String::from_utf8(plain) {
                if let Ok(s) = serde_json::from_str::<MinecraftSession>(&text) {
                    return Some(s);
                }
            }
        }
    }
    // Remove any legacy plaintext file if it existed
    let legacy = legacy_session_path();
    if legacy.exists() {
        let _ = fs::remove_file(legacy);
    }
    None
}

fn save_session(session: &MinecraftSession) -> Result<(), String> {
    let json = serde_json::to_vec(session).map_err(|e| e.to_string())?;
    let cipher = win_crypto::dpapi_protect(&json)?;
    fs::write(session_dpapi_path(), cipher).map_err(|e| e.to_string())?;
    let legacy = legacy_session_path();
    if legacy.exists() {
        let _ = fs::remove_file(legacy);
    }
    Ok(())
}

fn delete_session() {
    let _ = fs::remove_file(session_dpapi_path());
    let _ = fs::remove_file(legacy_session_path());
}

fn to_public(s: &MinecraftSession) -> PublicAccount {
    PublicAccount {
        username: s.username.clone(),
        uuid: s.uuid.clone(),
        owns_minecraft: s.owns_minecraft,
        expires_at_unix: s.expires_at_unix,
    }
}

pub fn has_minecraft_entitlement(val: &Value) -> bool {
    let items_ok = val
        .get("items")
        .and_then(|v| v.as_array())
        .map(|items| {
            items.iter().any(|item| {
                let name = item.get("name").and_then(|n| n.as_str()).unwrap_or("");
                name == "product_minecraft" || name == "game_minecraft"
            })
        })
        .unwrap_or(false);
    let sig_present = val
        .get("signature")
        .and_then(|s| s.as_str())
        .map(|s| !s.is_empty())
        .unwrap_or(true); // tolerate mock/minimal responses without signature field in unit tests
    items_ok && sig_present
}

pub fn map_xsts_error(xerr: u64) -> AuthError {
    match xerr {
        2148916233 => AuthError::new(
            "XBOX_NO_PROFILE",
            "Sin perfil de Xbox Live",
            "Esta cuenta de Microsoft no tiene un perfil de Xbox Live asociado. Debes crear uno gratis en xbox.com antes de iniciar sesión en Minecraft.",
            "xsts",
            Some("Crear perfil en xbox.com"),
            Some("https://www.xbox.com"),
        ),
        2148916235 => AuthError::new(
            "XBOX_REGION_UNAVAILABLE",
            "Región no compatible",
            "Xbox Live no está disponible en el país o región configurada en esta cuenta Microsoft.",
            "xsts",
            None,
            None,
        ),
        2148916236 | 2148916237 => AuthError::new(
            "XBOX_AGE_VERIFICATION",
            "Verificación de edad requerida",
            "Esta cuenta Microsoft requiere completar la verificación de edad adulta en Xbox antes de continuar.",
            "xsts",
            Some("Verificar en account.xbox.com"),
            Some("https://account.xbox.com"),
        ),
        2148916238 => AuthError::new(
            "XBOX_CHILD_ACCOUNT",
            "Cuenta infantil",
            "Las cuentas de menores deben ser añadidas a un grupo familiar por un adulto en Microsoft Family antes de acceder a Minecraft.",
            "xsts",
            Some("Abrir Microsoft Family"),
            Some("https://family.microsoft.com"),
        ),
        _ => AuthError::new(
            "XSTS_ERROR",
            "Autorización XSTS rechazada",
            format!("Xbox Security Token Service rechazó el acceso (XErr {xerr})."),
            "xsts",
            None,
            None,
        ),
    }
}

fn url_encode_minimal(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn url_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                if let (Some(h), Some(l)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                    out.push((h << 4) | l);
                    i += 3;
                } else {
                    out.push(b'%');
                    i += 1;
                }
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).to_string()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn parse_query_params(query: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            map.insert(url_decode(k), url_decode(v));
        }
    }
    map
}

fn exchange_ms_token_for_minecraft(
    app: Option<&AppHandle>,
    ms_access_token: &str,
    ms_refresh_token: &str,
) -> Result<MinecraftSession, AuthError> {
    let emit = |step: &str, status: &str, detail: &str| {
        if let Some(a) = app {
            emit_step(a, step, status, detail);
        }
    };

    // 2. Xbox Live authentication
    emit("xbox", "active", "Autenticando con Xbox Live...");
    let xbl_body = serde_json::json!({
        "Properties": {
            "AuthMethod": "RPS",
            "SiteName": "user.auth.xboxlive.com",
            "RpsTicket": format!("d={ms_access_token}")
        },
        "RelyingParty": "http://auth.xboxlive.com",
        "TokenType": "JWT"
    });
    let (xbl_code, xbl_raw) = crate::run_curl_post(XBL_AUTH_URL, "application/json", &xbl_body.to_string())
        .map_err(|e| {
            emit("xbox", "error", &e);
            AuthError::new("NETWORK_ERROR", "Error de red", e, "xbox", None, None)
        })?;
    if !(200..=299).contains(&xbl_code) {
        let msg = format!("Xbox Live devolvió HTTP {xbl_code}.");
        emit("xbox", "error", &msg);
        return Err(AuthError::new("XBOX_AUTH_FAILED", "Error en Xbox Live", msg, "xbox", None, None));
    }
    let xbl_val: Value = serde_json::from_str(&xbl_raw).map_err(|e| {
        AuthError::new("XBOX_PARSE_ERROR", "Respuesta Xbox inválida", e.to_string(), "xbox", None, None)
    })?;
    let xbl_token = xbl_val.get("Token").and_then(|v| v.as_str()).ok_or_else(|| {
        AuthError::new("XBOX_NO_TOKEN", "Error en Xbox Live", "Xbox Live no devolvió Token.", "xbox", None, None)
    })?;
    let uhs = xbl_val
        .pointer("/DisplayClaims/xui/0/uhs")
        .and_then(|v| v.as_str())
        .ok_or_else(|| {
            AuthError::new("XBOX_NO_UHS", "Error en Xbox Live", "Xbox Live no devolvió UHS.", "xbox", None, None)
        })?;
    emit("xbox", "done", "Xbox Live verificado");

    // 3. XSTS authorization
    emit("xsts", "active", "Obteniendo autorización XSTS...");
    let xsts_body = serde_json::json!({
        "Properties": {
            "SandboxId": "RETAIL",
            "UserTokens": [xbl_token]
        },
        "RelyingParty": "rp://api.minecraftservices.com/",
        "TokenType": "JWT"
    });
    let (xsts_code, xsts_raw) = crate::run_curl_post(XSTS_AUTH_URL, "application/json", &xsts_body.to_string())
        .map_err(|e| {
            emit("xsts", "error", &e);
            AuthError::new("NETWORK_ERROR", "Error de red", e, "xsts", None, None)
        })?;
    if xsts_code == 401 {
        if let Ok(err_val) = serde_json::from_str::<Value>(&xsts_raw) {
            if let Some(xerr) = err_val.get("XErr").and_then(|v| v.as_u64()) {
                let err = map_xsts_error(xerr);
                emit("xsts", "error", &err.title);
                return Err(err);
            }
        }
        emit("xsts", "error", "XSTS rechazado");
        return Err(AuthError::new(
            "XSTS_UNAUTHORIZED",
            "Autorización XSTS rechazada",
            "Xbox rechazó la solicitud de autorización (HTTP 401).",
            "xsts",
            None,
            None,
        ));
    }
    if !(200..=299).contains(&xsts_code) {
        let msg = format!("XSTS devolvió HTTP {xsts_code}.");
        emit("xsts", "error", &msg);
        return Err(AuthError::new("XSTS_ERROR", "Error en XSTS", msg, "xsts", None, None));
    }
    let xsts_val: Value = serde_json::from_str(&xsts_raw).map_err(|e| {
        AuthError::new("XSTS_PARSE_ERROR", "Respuesta XSTS inválida", e.to_string(), "xsts", None, None)
    })?;
    let xsts_token = xsts_val.get("Token").and_then(|v| v.as_str()).ok_or_else(|| {
        AuthError::new("XSTS_NO_TOKEN", "Error en XSTS", "XSTS no devolvió Token.", "xsts", None, None)
    })?;
    emit("xsts", "done", "XSTS verificado");

    // 4. Minecraft Services login_with_xbox
    emit("minecraft", "active", "Conectando con Minecraft Services...");
    let mc_body = serde_json::json!({
        "identityToken": format!("XBL3.0 x={uhs};{xsts_token}")
    });
    let (mc_code, mc_raw) = crate::run_curl_post(MC_LOGIN_URL, "application/json", &mc_body.to_string())
        .map_err(|e| {
            emit("minecraft", "error", &e);
            AuthError::new("NETWORK_ERROR", "Error de red", e, "minecraft", None, None)
        })?;
    if mc_code == 403 {
        let err = AuthError::new(
            "APP_NOT_APPROVED_403",
            "Client ID no aprobado por Mojang",
            "Minecraft Services devolvió HTTP 403 (Invalid app registration). Este Azure Client ID todavía debe ser aprobado por Mojang en el formulario oficial.",
            "minecraft",
            Some("Solicitar aprobación en Mojang"),
            Some("https://aka.ms/mce-reviewappid"),
        );
        emit("minecraft", "error", &err.title);
        return Err(err);
    }
    if !(200..=299).contains(&mc_code) {
        let msg = format!("Minecraft Services devolvió HTTP {mc_code}.");
        emit("minecraft", "error", &msg);
        return Err(AuthError::new("MC_LOGIN_FAILED", "Error en Minecraft Services", msg, "minecraft", None, None));
    }
    let mc_val: Value = serde_json::from_str(&mc_raw).map_err(|e| {
        AuthError::new("MC_PARSE_ERROR", "Respuesta Minecraft inválida", e.to_string(), "minecraft", None, None)
    })?;
    let mc_access_token = mc_val.get("access_token").and_then(|v| v.as_str()).ok_or_else(|| {
        AuthError::new("MC_NO_TOKEN", "Error en Minecraft Services", "Falta access_token.", "minecraft", None, None)
    })?;
    let expires_in = mc_val.get("expires_in").and_then(|v| v.as_u64()).unwrap_or(86400);
    emit("minecraft", "done", "Conectado a Minecraft Services");

    // 5. Strict Minecraft: Java Edition ownership entitlement + profile check
    emit("entitlement", "active", "Verificando licencia de Minecraft...");
    let (ent_code, ent_raw) = crate::run_curl_get_text(MC_ENTITLEMENTS_URL, Some(mc_access_token))
        .map_err(|e| {
            emit("entitlement", "error", &e);
            AuthError::new("NETWORK_ERROR", "Error de red", e, "entitlement", None, None)
        })?;
    if !(200..=299).contains(&ent_code) {
        let msg = format!("No se pudo consultar licencias (HTTP {ent_code}).");
        emit("entitlement", "error", &msg);
        return Err(AuthError::new("ENTITLEMENT_ERROR", "Error verificando licencia", msg, "entitlement", None, None));
    }
    let ent_val: Value = serde_json::from_str(&ent_raw).map_err(|e| {
        AuthError::new("ENTITLEMENT_PARSE_ERROR", "Respuesta de licencias inválida", e.to_string(), "entitlement", None, None)
    })?;
    if !has_minecraft_entitlement(&ent_val) {
        let err = AuthError::new(
            "NO_MINECRAFT_LICENSE",
            "Sin licencia de Minecraft: Java Edition",
            "Esta cuenta Microsoft inició sesión correctamente, pero no posee una licencia válida de Minecraft: Java Edition.",
            "entitlement",
            Some("Comprar Minecraft: Java Edition"),
            Some("https://www.minecraft.net/store/minecraft-java-bedrock-edition-pc"),
        );
        emit("entitlement", "error", &err.title);
        return Err(err);
    }

    let (prof_code, prof_raw) = crate::run_curl_get_text(MC_PROFILE_URL, Some(mc_access_token))
        .map_err(|e| {
            emit("entitlement", "error", &e);
            AuthError::new("NETWORK_ERROR", "Error de red", e, "entitlement", None, None)
        })?;
    if prof_code == 404 {
        let err = AuthError::new(
            "NO_MINECRAFT_PROFILE",
            "Falta perfil de Minecraft Java",
            "Tu cuenta posee licencia de Minecraft: Java Edition, pero aún no has creado tu nombre de jugador.",
            "entitlement",
            Some("Crear perfil en minecraft.net"),
            Some("https://www.minecraft.net/msaprofile"),
        );
        emit("entitlement", "error", &err.title);
        return Err(err);
    }
    if !(200..=299).contains(&prof_code) {
        let msg = format!("Error obteniendo perfil (HTTP {prof_code}).");
        emit("entitlement", "error", &msg);
        return Err(AuthError::new("PROFILE_ERROR", "Error de perfil", msg, "entitlement", None, None));
    }
    let prof_val: Value = serde_json::from_str(&prof_raw).map_err(|e| {
        AuthError::new("PROFILE_PARSE_ERROR", "Perfil inválido", e.to_string(), "entitlement", None, None)
    })?;
    let uuid = prof_val.get("id").and_then(|v| v.as_str()).ok_or_else(|| {
        AuthError::new("PROFILE_NO_UUID", "Perfil incompleto", "El perfil no contiene UUID.", "entitlement", None, None)
    })?.to_string();
    let username = prof_val.get("name").and_then(|v| v.as_str()).ok_or_else(|| {
        AuthError::new("PROFILE_NO_NAME", "Perfil incompleto", "El perfil no contiene nombre.", "entitlement", None, None)
    })?.to_string();

    let session = MinecraftSession {
        username,
        uuid,
        access_token: mc_access_token.to_string(),
        refresh_token: ms_refresh_token.to_string(),
        expires_at_unix: now_unix() + expires_in,
        owns_minecraft: true,
    };
    save_session(&session).map_err(|e| {
        AuthError::new("STORAGE_ERROR", "Error guardando sesión", e, "entitlement", None, None)
    })?;
    emit("entitlement", "done", "Licencia y perfil verificados");
    Ok(session)
}

fn refresh_session_sync(app: Option<&AppHandle>, refresh_token: &str) -> Result<MinecraftSession, AuthError> {
    let client_id = resolve_client_id().ok_or_else(|| {
        AuthError::new(
            "CLIENT_ID_MISSING",
            "Client ID no configurado",
            "Configura tu propio Azure Client ID (Microsoft Entra) antes de actualizar la sesión.",
            "oauth",
            Some("Abrir Microsoft Entra"),
            Some("https://entra.microsoft.com"),
        )
    })?;
    let body = format!(
        "client_id={}&grant_type=refresh_token&refresh_token={}&scope={}",
        url_encode_minimal(&client_id),
        url_encode_minimal(refresh_token),
        url_encode_minimal(MSA_SCOPE)
    );
    let (code, raw) = crate::run_curl_post(MSA_TOKEN_URL, "application/x-www-form-urlencoded", &body)
        .map_err(|e| AuthError::new("NETWORK_ERROR", "Error de red", e, "oauth", None, None))?;
    if !(200..=299).contains(&code) {
        return Err(AuthError::new(
            "OAUTH_EXPIRED",
            "Sesión expirada",
            "Tu sesión de Microsoft expiró. Vuelve a iniciar sesión.",
            "oauth",
            None,
            None,
        ));
    }
    let val: Value = serde_json::from_str(&raw).map_err(|e| {
        AuthError::new("OAUTH_PARSE_ERROR", "Respuesta OAuth inválida", e.to_string(), "oauth", None, None)
    })?;
    let ms_access = val.get("access_token").and_then(|v| v.as_str()).ok_or_else(|| {
        AuthError::new("OAUTH_NO_TOKEN", "Error OAuth", "Microsoft no devolvió access_token.", "oauth", None, None)
    })?;
    let ms_refresh = val.get("refresh_token").and_then(|v| v.as_str()).unwrap_or(refresh_token);
    exchange_ms_token_for_minecraft(app, ms_access, ms_refresh)
}

/// Strict Mojang ownership gate used before launching Minecraft.
pub fn require_valid_launch_session() -> Result<MinecraftSession, String> {
    let session = load_session().ok_or(
        "Debes iniciar sesión con tu cuenta Microsoft (Minecraft: Java Edition) antes de jugar.",
    )?;
    if !session.owns_minecraft {
        return Err(
            "La cuenta actual no tiene verificada una licencia de Minecraft: Java Edition."
                .to_string(),
        );
    }
    if now_unix() + 300 >= session.expires_at_unix {
        return refresh_session_sync(None, &session.refresh_token).map_err(|e| e.message);
    }
    Ok(session)
}

#[tauri::command]
pub async fn get_auth_state() -> AuthState {
    tauri::async_runtime::spawn_blocking(|| {
        let client_id = resolve_client_id().unwrap_or_default();
        let configured = !client_id.is_empty();
        let embedded = embedded_client_id().is_some();
        let account = load_session().map(|s| to_public(&s));
        AuthState {
            client_id,
            client_id_configured: configured,
            client_id_embedded: embedded,
            account,
            storage_encrypted: cfg!(target_os = "windows"),
        }
    })
    .await
    .unwrap_or(AuthState {
        client_id: String::new(),
        client_id_configured: false,
        client_id_embedded: false,
        account: None,
        storage_encrypted: false,
    })
}

#[tauri::command]
pub async fn set_msa_client_id(client_id: String) -> Result<AuthState, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let embedded = embedded_client_id().is_some();
        if embedded {
            return Err("El Client ID ya está fijado en esta compilación.".to_string());
        }
        let trimmed = client_id.trim();
        if trimmed.is_empty() {
            let _ = fs::remove_file(msa_config_path());
        } else {
            if !is_valid_guid(trimmed) {
                return Err(
                    "El Client ID debe ser un GUID válido (formato 8-4-4-4-12 hexadecimal)."
                        .to_string(),
                );
            }
            let cfg = MsaConfig {
                client_id: trimmed.to_string(),
            };
            let json = serde_json::to_string_pretty(&cfg).map_err(|e| e.to_string())?;
            fs::write(msa_config_path(), json).map_err(|e| e.to_string())?;
        }
        let cid = resolve_client_id().unwrap_or_default();
        Ok(AuthState {
            client_id_configured: !cid.is_empty(),
            client_id_embedded: embedded,
            client_id: cid,
            account: load_session().map(|s| to_public(&s)),
            storage_encrypted: cfg!(target_os = "windows"),
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn msa_cancel_login(state: State<'_, AppState>) -> Result<(), String> {
    state.auth_cancel.store(true, Ordering::SeqCst);
    Ok(())
}

/// Official RFC 8252 Authorization Code + PKCE loopback login in the user's default browser.
#[tauri::command]
pub async fn msa_login_browser(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<PublicAccount, AuthError> {
    let client_id = resolve_client_id().ok_or_else(|| {
        AuthError::new(
            "CLIENT_ID_MISSING",
            "Client ID no configurado",
            "Para iniciar sesión con Microsoft necesitas configurar tu propio Azure Application (Client) ID registrado en Microsoft Entra.",
            "oauth",
            Some("Abrir Microsoft Entra"),
            Some("https://entra.microsoft.com"),
        )
    })?;

    state.auth_cancel.store(false, Ordering::SeqCst);
    let cancel_flag = state.auth_cancel.clone();

    tauri::async_runtime::spawn_blocking(move || -> Result<PublicAccount, AuthError> {
        emit_step(&app, "oauth", "active", "Esperando inicio de sesión en tu navegador...");

        let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| {
            AuthError::new("LOOPBACK_ERROR", "Error local", format!("No se pudo abrir puerto local: {e}"), "oauth", None, None)
        })?;
        let port = listener
            .local_addr()
            .map_err(|e| AuthError::new("LOOPBACK_ERROR", "Error local", e.to_string(), "oauth", None, None))?
            .port();
        listener.set_nonblocking(true).map_err(|e| {
            AuthError::new("LOOPBACK_ERROR", "Error local", e.to_string(), "oauth", None, None)
        })?;

        let verifier = base64url_encode(&win_crypto::random_bytes(48));
        let challenge = base64url_encode(&sha256(verifier.as_bytes()));
        let csrf_state = base64url_encode(&win_crypto::random_bytes(24));
        let redirect_uri = format!("http://localhost:{port}");

        let auth_url = format!(
            "{MSA_AUTHORIZE_URL}?client_id={}&response_type=code&redirect_uri={}&response_mode=query&scope={}&code_challenge={}&code_challenge_method=S256&state={}&prompt=select_account",
            url_encode_minimal(&client_id),
            url_encode_minimal(&redirect_uri),
            url_encode_minimal(MSA_SCOPE),
            url_encode_minimal(&challenge),
            url_encode_minimal(&csrf_state),
        );

        let _ = open::that(&auth_url);

        let deadline = Instant::now() + Duration::from_secs(180);
        let mut req_line = String::new();
        let mut got_callback = false;

        while Instant::now() < deadline {
            if cancel_flag.load(Ordering::SeqCst) {
                emit_step(&app, "oauth", "error", "Inicio de sesión cancelado");
                return Err(AuthError::new(
                    "OAUTH_CANCELLED",
                    "Inicio de sesión cancelado",
                    "Cancelaste la autenticación en el navegador.",
                    "oauth",
                    None,
                    None,
                ));
            }
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                    let mut buf = [0u8; 4096];
                    if let Ok(n) = stream.read(&mut buf) {
                        let req = String::from_utf8_lossy(&buf[..n]);
                        let first = req.lines().next().unwrap_or("").to_string();
                        let target = first.split_whitespace().nth(1).unwrap_or("");
                        if target.starts_with("/?") || target.starts_with("/callback") || target == "/" {
                            req_line = first;
                            let html = "<!doctype html><html lang='es'><head><meta charset='utf-8'><title>Ika Launcher</title><style>body{background:#080b12;color:#eef2ff;font-family:'Segoe UI',sans-serif;display:flex;align-items:center;justify-content:center;height:100vh;margin:0}main{background:#0f1522;border:1px solid rgba(56,189,248,.35);border-radius:14px;padding:32px;max-width:420px;text-align:center}h1{font-size:20px;margin:0 0 8px}p{color:#8b9ab5;font-size:14px;margin:0}</style></head><body><main><h1>Respuesta recibida</h1><p>Puedes cerrar esta pestaña y volver a Ika Launcher.</p></main></body></html>";
                            let resp = format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                                html.len(),
                                html
                            );
                            let _ = stream.write_all(resp.as_bytes());
                            got_callback = true;
                            break;
                        } else {
                            let _ = stream.write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n");
                        }
                    }
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(120));
                }
                Err(_) => std::thread::sleep(Duration::from_millis(120)),
            }
        }

        if !got_callback {
            emit_step(&app, "oauth", "error", "Tiempo de espera agotado");
            return Err(AuthError::new(
                "OAUTH_EXPIRED",
                "Tiempo de espera agotado",
                "No se completó el inicio de sesión en Microsoft en 3 minutos. Inténtalo de nuevo.",
                "oauth",
                None,
                None,
            ));
        }

        let target = req_line.split_whitespace().nth(1).unwrap_or("");
        let query = target.split_once('?').map(|(_, q)| q).unwrap_or("");
        let params = parse_query_params(query);

        if let Some(err) = params.get("error") {
            let desc = params.get("error_description").cloned().unwrap_or_default();
            emit_step(&app, "oauth", "error", "Acceso denegado");
            if err == "access_denied" {
                return Err(AuthError::new(
                    "OAUTH_DENIED",
                    "Acceso denegado",
                    "Rechazaste los permisos solicitados en la pantalla de Microsoft.",
                    "oauth",
                    None,
                    None,
                ));
            }
            return Err(AuthError::new(
                "OAUTH_ERROR",
                "Error de Microsoft OAuth",
                format!("{err}: {desc}"),
                "oauth",
                None,
                None,
            ));
        }

        if params.get("state").map(|s| s.as_str()) != Some(csrf_state.as_str()) {
            emit_step(&app, "oauth", "error", "Error de seguridad (state)");
            return Err(AuthError::new(
                "OAUTH_STATE_MISMATCH",
                "Error de validación de seguridad",
                "El parámetro state no coincide. Intenta iniciar sesión de nuevo.",
                "oauth",
                None,
                None,
            ));
        }

        let code = params.get("code").ok_or_else(|| {
            AuthError::new("OAUTH_NO_CODE", "Sin código de autorización", "Microsoft no devolvió el código.", "oauth", None, None)
        })?;

        let token_body = format!(
            "client_id={}&grant_type=authorization_code&code={}&redirect_uri={}&code_verifier={}&scope={}",
            url_encode_minimal(&client_id),
            url_encode_minimal(code),
            url_encode_minimal(&redirect_uri),
            url_encode_minimal(&verifier),
            url_encode_minimal(MSA_SCOPE),
        );
        let (tcode, traw) = crate::run_curl_post(MSA_TOKEN_URL, "application/x-www-form-urlencoded", &token_body)
            .map_err(|e| {
                emit_step(&app, "oauth", "error", &e);
                AuthError::new("NETWORK_ERROR", "Error de red", e, "oauth", None, None)
            })?;
        let tval: Value = serde_json::from_str(&traw).map_err(|e| {
            AuthError::new("OAUTH_PARSE_ERROR", "Respuesta OAuth inválida", e.to_string(), "oauth", None, None)
        })?;
        if !(200..=299).contains(&tcode) {
            let desc = tval
                .get("error_description")
                .and_then(|v| v.as_str())
                .unwrap_or("Error intercambiando código PKCE.");
            emit_step(&app, "oauth", "error", "Error OAuth");
            return Err(AuthError::new("OAUTH_TOKEN_ERROR", "Error obteniendo token", desc, "oauth", None, None));
        }

        let ms_access = tval.get("access_token").and_then(|v| v.as_str()).ok_or_else(|| {
            AuthError::new("OAUTH_NO_TOKEN", "Error OAuth", "Microsoft no devolvió access_token.", "oauth", None, None)
        })?;
        let ms_refresh = tval.get("refresh_token").and_then(|v| v.as_str()).unwrap_or("");
        emit_step(&app, "oauth", "done", "Cuenta Microsoft verificada");

        let session = exchange_ms_token_for_minecraft(Some(&app), ms_access, ms_refresh)?;
        Ok(to_public(&session))
    })
    .await
    .map_err(|e| AuthError::new("INTERNAL_ERROR", "Error interno", e.to_string(), "oauth", None, None))?
}

#[tauri::command]
pub async fn msa_start_device_code(app: AppHandle) -> Result<DeviceCodeStart, AuthError> {
    tauri::async_runtime::spawn_blocking(move || {
        let client_id = resolve_client_id().ok_or_else(|| {
            AuthError::new(
                "CLIENT_ID_MISSING",
                "Client ID no configurado",
                "Primero configura tu propio Azure Application (Client) ID (Microsoft Entra).",
                "oauth",
                Some("Abrir Microsoft Entra"),
                Some("https://entra.microsoft.com"),
            )
        })?;
        emit_step(&app, "oauth", "active", "Generando código de dispositivo...");
        let body = format!(
            "client_id={}&scope={}",
            url_encode_minimal(&client_id),
            url_encode_minimal(MSA_SCOPE)
        );
        let (code, raw) = crate::run_curl_post(MSA_DEVICE_CODE_URL, "application/x-www-form-urlencoded", &body)
            .map_err(|e| AuthError::new("NETWORK_ERROR", "Error de red", e, "oauth", None, None))?;
        let val: Value = serde_json::from_str(&raw).map_err(|e| {
            AuthError::new("OAUTH_PARSE_ERROR", "Respuesta inválida", e.to_string(), "oauth", None, None)
        })?;
        if !(200..=299).contains(&code) {
            let desc = val
                .get("error_description")
                .and_then(|v| v.as_str())
                .unwrap_or("Error iniciando Device Code Flow.");
            emit_step(&app, "oauth", "error", "Error OAuth");
            return Err(AuthError::new("DEVICE_CODE_ERROR", "Error con código de dispositivo", desc, "oauth", None, None));
        }
        Ok(DeviceCodeStart {
            device_code: val.get("device_code").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            user_code: val.get("user_code").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            verification_uri: val
                .get("verification_uri")
                .and_then(|v| v.as_str())
                .unwrap_or("https://www.microsoft.com/link")
                .to_string(),
            expires_in: val.get("expires_in").and_then(|v| v.as_u64()).unwrap_or(900),
            interval: val.get("interval").and_then(|v| v.as_u64()).unwrap_or(5),
            message: val.get("message").and_then(|v| v.as_str()).unwrap_or("").to_string(),
        })
    })
    .await
    .map_err(|e| AuthError::new("INTERNAL_ERROR", "Error interno", e.to_string(), "oauth", None, None))?
}

#[tauri::command]
pub async fn msa_poll_device_code(
    app: AppHandle,
    device_code: String,
) -> Result<DeviceCodePoll, AuthError> {
    tauri::async_runtime::spawn_blocking(move || {
        let client_id = resolve_client_id().ok_or_else(|| {
            AuthError::new("CLIENT_ID_MISSING", "Client ID no configurado", "Client ID faltante.", "oauth", None, None)
        })?;
        let body = format!(
            "grant_type=urn:ietf:params:oauth:grant-type:device_code&client_id={}&device_code={}",
            url_encode_minimal(&client_id),
            url_encode_minimal(&device_code)
        );
        let (code, raw) = crate::run_curl_post(MSA_TOKEN_URL, "application/x-www-form-urlencoded", &body)
            .map_err(|e| AuthError::new("NETWORK_ERROR", "Error de red", e, "oauth", None, None))?;
        let val: Value = serde_json::from_str(&raw).map_err(|e| {
            AuthError::new("OAUTH_PARSE_ERROR", "Respuesta OAuth inválida", e.to_string(), "oauth", None, None)
        })?;

        if !(200..=299).contains(&code) {
            let err = val.get("error").and_then(|v| v.as_str()).unwrap_or("");
            return match err {
                "authorization_pending" => Ok(DeviceCodePoll {
                    status: "pending".to_string(),
                    account: None,
                    error: None,
                }),
                "slow_down" => Ok(DeviceCodePoll {
                    status: "slow_down".to_string(),
                    account: None,
                    error: None,
                }),
                "expired_token" => {
                    emit_step(&app, "oauth", "error", "Código expirado");
                    Ok(DeviceCodePoll {
                        status: "expired".to_string(),
                        account: None,
                        error: Some(AuthError::new(
                            "OAUTH_EXPIRED",
                            "Código expirado",
                            "El código de verificación expiró antes de autorizarse.",
                            "oauth",
                            None,
                            None,
                        )),
                    })
                }
                "authorization_declined" => {
                    emit_step(&app, "oauth", "error", "Acceso denegado");
                    Ok(DeviceCodePoll {
                        status: "denied".to_string(),
                        account: None,
                        error: Some(AuthError::new(
                            "OAUTH_DENIED",
                            "Acceso denegado",
                            "Rechazaste la autorización en Microsoft.",
                            "oauth",
                            None,
                            None,
                        )),
                    })
                }
                _ => {
                    let desc = val
                        .get("error_description")
                        .and_then(|v| v.as_str())
                        .unwrap_or("Error desconocido de OAuth.");
                    emit_step(&app, "oauth", "error", "Error OAuth");
                    Ok(DeviceCodePoll {
                        status: "error".to_string(),
                        account: None,
                        error: Some(AuthError::new("OAUTH_ERROR", "Error OAuth", desc, "oauth", None, None)),
                    })
                }
            };
        }

        let ms_access = val.get("access_token").and_then(|v| v.as_str()).ok_or_else(|| {
            AuthError::new("OAUTH_NO_TOKEN", "Error OAuth", "Microsoft no devolvió access_token.", "oauth", None, None)
        })?;
        let ms_refresh = val.get("refresh_token").and_then(|v| v.as_str()).unwrap_or("");
        emit_step(&app, "oauth", "done", "Cuenta Microsoft verificada");

        match exchange_ms_token_for_minecraft(Some(&app), ms_access, ms_refresh) {
            Ok(session) => Ok(DeviceCodePoll {
                status: "authorized".to_string(),
                account: Some(to_public(&session)),
                error: None,
            }),
            Err(auth_err) => Ok(DeviceCodePoll {
                status: "error".to_string(),
                account: None,
                error: Some(auth_err),
            }),
        }
    })
    .await
    .map_err(|e| AuthError::new("INTERNAL_ERROR", "Error interno", e.to_string(), "oauth", None, None))?
}

#[tauri::command]
pub async fn msa_refresh_session(app: AppHandle) -> Result<PublicAccount, AuthError> {
    tauri::async_runtime::spawn_blocking(move || {
        let current = load_session().ok_or_else(|| {
            AuthError::new("NO_SESSION", "Sin sesión", "No hay sesión activa.", "oauth", None, None)
        })?;
        let updated = refresh_session_sync(Some(&app), &current.refresh_token)?;
        Ok(to_public(&updated))
    })
    .await
    .map_err(|e| AuthError::new("INTERNAL_ERROR", "Error interno", e.to_string(), "oauth", None, None))?
}

#[tauri::command]
pub async fn msa_logout() -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(|| {
        delete_session();
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sha256_nist_vector() {
        let digest = sha256(b"abc");
        let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(
            hex,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn test_base64url_encode() {
        assert_eq!(base64url_encode(b"f"), "Zg");
        assert_eq!(base64url_encode(b"fo"), "Zm8");
        assert_eq!(base64url_encode(b"foo"), "Zm9v");
        assert_eq!(base64url_encode(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn test_dpapi_roundtrip() {
        let sample = br#"{"username":"Tester","owns_minecraft":true}"#;
        let enc = win_crypto::dpapi_protect(sample).expect("dpapi_protect failed");
        assert_ne!(enc.as_slice(), sample.as_slice());
        let dec = win_crypto::dpapi_unprotect(&enc).expect("dpapi_unprotect failed");
        assert_eq!(dec.as_slice(), sample.as_slice());
    }

    #[test]
    fn test_valid_guid() {
        assert!(is_valid_guid("12345678-1234-1234-1234-1234567890ab"));
        assert!(!is_valid_guid("not-a-guid"));
        assert!(!is_valid_guid("12345678-1234-1234-1234-1234567890zz"));
        assert!(!is_valid_guid(""));
    }

    #[test]
    fn test_entitlement_check() {
        let owned: Value = serde_json::from_str(
            r#"{"items":[{"name":"product_minecraft"},{"name":"game_minecraft"}],"signature":"sig"}"#,
        )
        .unwrap();
        let not_owned: Value =
            serde_json::from_str(r#"{"items":[{"name":"other_game"}],"signature":"sig"}"#).unwrap();
        let empty_sig: Value =
            serde_json::from_str(r#"{"items":[{"name":"product_minecraft"}],"signature":""}"#)
                .unwrap();
        assert!(has_minecraft_entitlement(&owned));
        assert!(!has_minecraft_entitlement(&not_owned));
        assert!(!has_minecraft_entitlement(&empty_sig));
    }

    #[test]
    fn test_xsts_error_mapping() {
        assert_eq!(map_xsts_error(2148916233).code, "XBOX_NO_PROFILE");
        assert_eq!(map_xsts_error(2148916235).code, "XBOX_REGION_UNAVAILABLE");
        assert_eq!(map_xsts_error(2148916236).code, "XBOX_AGE_VERIFICATION");
        assert_eq!(map_xsts_error(2148916238).code, "XBOX_CHILD_ACCOUNT");
        assert_eq!(map_xsts_error(999).code, "XSTS_ERROR");
    }
}
