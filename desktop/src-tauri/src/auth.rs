use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use chrono::Utc;
use directories::ProjectDirs;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::time::{Duration, Instant};

const OAUTH_AUTH_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const OAUTH_TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const DRIVE_ABOUT_URL: &str = "https://www.googleapis.com/drive/v3/about?fields=user(emailAddress,displayName)";
const DRIVE_SCOPE: &str = "https://www.googleapis.com/auth/drive.file";
const KEYRING_SERVICE: &str = "com.rleonrlg.clipdrive";
const KEYRING_USER: &str = "google_oauth_session";

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct StoredSession {
    pub client_id: String,
    #[serde(default)]
    pub client_secret: Option<String>,
    #[serde(default)]
    pub access_token: Option<String>,
    #[serde(default)]
    pub refresh_token: Option<String>,
    /// Unix timestamp (seconds) when access_token expires
    #[serde(default)]
    pub expires_at: Option<i64>,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub display_name: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AuthStatus {
    pub configured: bool,
    pub connected: bool,
    pub client_id_hint: Option<String>,
    pub has_client_secret: bool,
    pub email: Option<String>,
    pub display_name: Option<String>,
    pub expires_at: Option<i64>,
}

#[derive(Debug, Deserialize)]
struct TokenResponse {
    access_token: String,
    #[serde(default)]
    refresh_token: Option<String>,
    #[serde(default)]
    expires_in: Option<i64>,
}

#[derive(Debug, Deserialize)]
struct DriveAboutResponse {
    user: Option<DriveUser>,
}

#[derive(Debug, Deserialize)]
struct DriveUser {
    #[serde(rename = "emailAddress")]
    email_address: Option<String>,
    #[serde(rename = "displayName")]
    display_name: Option<String>,
}

fn fallback_session_path() -> Result<PathBuf, String> {
    let base = ProjectDirs::from("com", "rleonrlg", "ClipDrive")
        .map(|d| d.config_dir().to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));
    std::fs::create_dir_all(&base)
        .map_err(|e| format!("No se pudo crear la carpeta de configuración: {e}"))?;
    Ok(base.join("oauth_session.json"))
}

/// Loads session from OS keyring (Windows Credential Manager) with a local JSON fallback.
pub fn load_session() -> StoredSession {
    let mut session = if let Ok(entry) = keyring::Entry::new(KEYRING_SERVICE, KEYRING_USER) {
        match entry.get_password() {
            Ok(json) => serde_json::from_str::<StoredSession>(&json).unwrap_or_default(),
            Err(_) => StoredSession::default(),
        }
    } else {
        StoredSession::default()
    };

    if session.client_id.is_empty() && session.refresh_token.is_none() {
        if let Ok(path) = fallback_session_path() {
            if let Ok(content) = std::fs::read_to_string(path) {
                if let Ok(file_session) = serde_json::from_str::<StoredSession>(&content) {
                    session = file_session;
                }
            }
        }
    }

    // Allow env vars to provide defaults when not yet configured in UI
    if session.client_id.trim().is_empty() {
        if let Ok(env_id) = std::env::var("CLIPDRIVE_GOOGLE_CLIENT_ID") {
            if !env_id.trim().is_empty() {
                session.client_id = env_id.trim().to_string();
            }
        }
    }
    if session.client_secret.as_deref().unwrap_or("").is_empty() {
        if let Ok(env_secret) = std::env::var("CLIPDRIVE_GOOGLE_CLIENT_SECRET") {
            if !env_secret.trim().is_empty() {
                session.client_secret = Some(env_secret.trim().to_string());
            }
        }
    }

    session
}

/// Saves session into OS keyring (Windows Credential Manager). Falls back to local file if keyring is unavailable.
pub fn save_session(session: &StoredSession) -> Result<(), String> {
    let serialized = serde_json::to_string(session)
        .map_err(|e| format!("No se pudo serializar la sesión OAuth: {e}"))?;

    if let Ok(entry) = keyring::Entry::new(KEYRING_SERVICE, KEYRING_USER) {
        if entry.set_password(&serialized).is_ok() {
            // Remove legacy fallback file if it exists
            if let Ok(path) = fallback_session_path() {
                let _ = std::fs::remove_file(path);
            }
            return Ok(());
        }
    }

    let path = fallback_session_path()?;
    std::fs::write(&path, serialized)
        .map_err(|e| format!("No se pudo guardar la sesión OAuth local: {e}"))?;
    Ok(())
}

pub fn save_client_config(client_id: String, client_secret: Option<String>) -> Result<AuthStatus, String> {
    let trimmed_id = client_id.trim().to_string();
    if trimmed_id.is_empty() {
        return Err("Debes ingresar un Google Desktop Client ID válido.".to_string());
    }

    let mut session = load_session();
    let changed_client = session.client_id != trimmed_id;
    session.client_id = trimmed_id;
    session.client_secret = client_secret
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    if changed_client {
        session.access_token = None;
        session.refresh_token = None;
        session.expires_at = None;
        session.email = None;
        session.display_name = None;
    }

    save_session(&session)?;
    Ok(status_from_session(&session))
}

pub fn sign_out() -> Result<AuthStatus, String> {
    let mut session = load_session();
    session.access_token = None;
    session.refresh_token = None;
    session.expires_at = None;
    session.email = None;
    session.display_name = None;
    save_session(&session)?;
    Ok(status_from_session(&session))
}

pub fn get_status() -> AuthStatus {
    let session = load_session();
    status_from_session(&session)
}

fn status_from_session(session: &StoredSession) -> AuthStatus {
    let configured = !session.client_id.trim().is_empty();
    let connected = session.refresh_token.is_some()
        || (session.access_token.is_some()
            && session
                .expires_at
                .map(|exp| exp > Utc::now().timestamp() + 30)
                .unwrap_or(false));

    let client_id_hint = if configured {
        let id = session.client_id.trim();
        if id.len() > 22 {
            Some(format!("{}…{}", &id[..12], &id[id.len() - 8..]))
        } else {
            Some(id.to_string())
        }
    } else {
        None
    };

    AuthStatus {
        configured,
        connected,
        client_id_hint,
        has_client_secret: session
            .client_secret
            .as_deref()
            .map(|s| !s.is_empty())
            .unwrap_or(false),
        email: session.email.clone(),
        display_name: session.display_name.clone(),
        expires_at: session.expires_at,
    }
}

fn random_urlsafe(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    rand::thread_rng().fill_bytes(&mut buf);
    URL_SAFE_NO_PAD.encode(buf)
}

fn pkce_challenge(verifier: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(verifier.as_bytes());
    URL_SAFE_NO_PAD.encode(hasher.finalize())
}

fn open_in_browser(url: &str) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("rundll32")
            .args(["url.dll,FileProtocolHandler", url])
            .spawn()
            .map_err(|e| format!("No se pudo abrir el navegador: {e}"))?;
        return Ok(());
    }

    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(url)
            .spawn()
            .map_err(|e| format!("No se pudo abrir el navegador: {e}"))?;
        return Ok(());
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(url)
            .spawn()
            .map_err(|e| format!("No se pudo abrir el navegador: {e}"))?;
        return Ok(());
    }
}

fn parse_query_params(raw_query: &str) -> HashMap<String, String> {
    url::form_urlencoded::parse(raw_query.as_bytes())
        .into_owned()
        .collect()
}

fn write_http_html(stream: &mut std::net::TcpStream, status_line: &str, title: &str, message: &str) {
    let html = format!(
        "<!doctype html><html lang=\"es\"><head><meta charset=\"utf-8\"><title>{title}</title>\
         <style>body{{margin:0;min-height:100vh;display:grid;place-items:center;background:#0e1118;color:#f3f5fa;\
         font-family:system-ui,-apple-system,Segoe UI,Roboto,sans-serif}}\
         .card{{background:#161b26;border:1px solid rgba(255,255,255,.1);border-radius:16px;padding:28px 32px;max-width:420px;text-align:center}}\
         h1{{font-size:20px;margin:0 0 10px}}p{{color:#98a2b8;font-size:14px;line-height:1.5;margin:0}}</style></head>\
         <body><div class=\"card\"><h1>{title}</h1><p>{message}</p></div></body></html>"
    );
    let response = format!(
        "HTTP/1.1 {status_line}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{html}",
        html.len()
    );
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.flush();
}

fn wait_for_oauth_callback(listener: TcpListener, expected_state: &str) -> Result<String, String> {
    listener
        .set_nonblocking(true)
        .map_err(|e| format!("Error configurando listener loopback: {e}"))?;
    let deadline = Instant::now() + Duration::from_secs(180);

    loop {
        if Instant::now() >= deadline {
            return Err("Tiempo agotado esperando la autorización de Google (3 minutos).".to_string());
        }

        match listener.accept() {
            Ok((mut stream, _)) => {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                if n == 0 {
                    continue;
                }
                let req = String::from_utf8_lossy(&buf[..n]);
                let first_line = req.lines().next().unwrap_or("");
                let target = first_line.split_whitespace().nth(1).unwrap_or("/");

                // Ignore favicon or unrelated probes
                if target.starts_with("/favicon") {
                    let _ = stream.write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n");
                    continue;
                }

                let query = target.splitn(2, '?').nth(1).unwrap_or("");
                let params = parse_query_params(query);

                if let Some(err) = params.get("error") {
                    write_http_html(
                        &mut stream,
                        "400 Bad Request",
                        "Autorización cancelada",
                        "No se otorgó permiso a ClipDrive. Puedes cerrar esta pestaña e intentarlo de nuevo.",
                    );
                    return Err(format!("Google devolvió error OAuth: {err}"));
                }

                let state = params.get("state").cloned().unwrap_or_default();
                if state != expected_state {
                    write_http_html(
                        &mut stream,
                        "400 Bad Request",
                        "Estado inválido",
                        "La respuesta OAuth no coincide con la solicitud activa. Intenta iniciar sesión otra vez.",
                    );
                    return Err("Validación de estado (CSRF) fallida en OAuth loopback.".to_string());
                }

                if let Some(code) = params.get("code") {
                    write_http_html(
                        &mut stream,
                        "200 OK",
                        "¡Google Drive conectado!",
                        "ClipDrive recibió autorización correctamente. Ya puedes cerrar esta pestaña y volver a la app.",
                    );
                    return Ok(code.clone());
                }
            }
            Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(120));
            }
            Err(e) => {
                return Err(format!("Error recibiendo callback OAuth loopback: {e}"));
            }
        }
    }
}

async fn fetch_drive_user(client: &reqwest::Client, access_token: &str) -> (Option<String>, Option<String>) {
    let res = client
        .get(DRIVE_ABOUT_URL)
        .bearer_auth(access_token)
        .send()
        .await;
    let Ok(resp) = res else {
        return (None, None);
    };
    if !resp.status().is_success() {
        return (None, None);
    }
    let Ok(data) = resp.json::<DriveAboutResponse>().await else {
        return (None, None);
    };
    match data.user {
        Some(u) => (u.email_address, u.display_name),
        None => (None, None),
    }
}

/// Runs the interactive Google OAuth 2.0 loopback flow (PKCE S256) using minimal `drive.file` scope.
pub async fn sign_in_loopback() -> Result<AuthStatus, String> {
    let mut session = load_session();
    let client_id = session.client_id.trim().to_string();
    if client_id.is_empty() {
        return Err(
            "Primero configura tu Google Desktop Client ID (Google Cloud Console → Credenciales → App de escritorio)."
                .to_string(),
        );
    }

    let listener = TcpListener::bind("127.0.0.1:0")
        .map_err(|e| format!("No se pudo abrir el puerto local loopback: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("No se pudo leer el puerto local loopback: {e}"))?
        .port();
    let redirect_uri = format!("http://127.0.0.1:{port}");

    let verifier = random_urlsafe(32);
    let challenge = pkce_challenge(&verifier);
    let state = random_urlsafe(16);

    let mut auth_url = url::Url::parse(OAUTH_AUTH_URL)
        .map_err(|e| format!("URL OAuth inválida: {e}"))?;
    auth_url
        .query_pairs_mut()
        .append_pair("client_id", &client_id)
        .append_pair("redirect_uri", &redirect_uri)
        .append_pair("response_type", "code")
        .append_pair("scope", DRIVE_SCOPE)
        .append_pair("code_challenge", &challenge)
        .append_pair("code_challenge_method", "S256")
        .append_pair("access_type", "offline")
        .append_pair("prompt", "consent")
        .append_pair("state", &state);

    open_in_browser(auth_url.as_str())?;

    let expected_state = state.clone();
    let code = tokio::task::spawn_blocking(move || wait_for_oauth_callback(listener, &expected_state))
        .await
        .map_err(|e| format!("Error interno esperando OAuth: {e}"))??;

    let mut form: Vec<(&str, &str)> = vec![
        ("code", &code),
        ("client_id", &client_id),
        ("redirect_uri", &redirect_uri),
        ("grant_type", "authorization_code"),
        ("code_verifier", &verifier),
    ];
    let secret_owned = session.client_secret.clone().unwrap_or_default();
    if !secret_owned.is_empty() {
        form.push(("client_secret", &secret_owned));
    }

    let client = reqwest::Client::new();
    let token_res = client
        .post(OAUTH_TOKEN_URL)
        .form(&form)
        .send()
        .await
        .map_err(|e| format!("Error intercambiando código OAuth por token: {e}"))?;

    if !token_res.status().is_success() {
        let text = token_res.text().await.unwrap_or_default();
        return Err(format!("Google rechazó el intercambio de token: {text}"));
    }

    let token_data: TokenResponse = token_res
        .json()
        .await
        .map_err(|e| format!("Respuesta de token OAuth inválida: {e}"))?;

    let expires_at = Utc::now().timestamp() + token_data.expires_in.unwrap_or(3600);
    let (email, display_name) = fetch_drive_user(&client, &token_data.access_token).await;

    session.access_token = Some(token_data.access_token);
    if let Some(rt) = token_data.refresh_token {
        session.refresh_token = Some(rt);
    }
    session.expires_at = Some(expires_at);
    if email.is_some() {
        session.email = email;
    }
    if display_name.is_some() {
        session.display_name = display_name;
    }

    save_session(&session)?;
    Ok(status_from_session(&session))
}

/// Returns a valid access token, automatically refreshing with `refresh_token` if needed.
pub async fn get_valid_access_token() -> Result<String, String> {
    let mut session = load_session();
    let now = Utc::now().timestamp();

    if let (Some(token), Some(exp)) = (&session.access_token, session.expires_at) {
        if exp > now + 60 {
            return Ok(token.clone());
        }
    }

    let refresh_token = session
        .refresh_token
        .clone()
        .ok_or_else(|| "Tu sesión de Google Drive no está conectada. Inicia sesión primero.".to_string())?;
    let client_id = session.client_id.trim().to_string();
    if client_id.is_empty() {
        return Err("Falta el Google Desktop Client ID para refrescar el token.".to_string());
    }

    let mut form: Vec<(&str, &str)> = vec![
        ("refresh_token", &refresh_token),
        ("client_id", &client_id),
        ("grant_type", "refresh_token"),
    ];
    let secret_owned = session.client_secret.clone().unwrap_or_default();
    if !secret_owned.is_empty() {
        form.push(("client_secret", &secret_owned));
    }

    let client = reqwest::Client::new();
    let res = client
        .post(OAUTH_TOKEN_URL)
        .form(&form)
        .send()
        .await
        .map_err(|e| format!("Error refrescando token de Google Drive: {e}"))?;

    if !res.status().is_success() {
        let text = res.text().await.unwrap_or_default();
        return Err(format!("No se pudo renovar el acceso a Google Drive (vuelve a iniciar sesión): {text}"));
    }

    let token_data: TokenResponse = res
        .json()
        .await
        .map_err(|e| format!("Respuesta inválida al refrescar token: {e}"))?;

    let expires_at = Utc::now().timestamp() + token_data.expires_in.unwrap_or(3600);
    session.access_token = Some(token_data.access_token.clone());
    session.expires_at = Some(expires_at);
    if let Some(new_rt) = token_data.refresh_token {
        session.refresh_token = Some(new_rt);
    }
    save_session(&session)?;

    Ok(token_data.access_token)
}
