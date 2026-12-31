use reqwest::header::{AUTHORIZATION, CONTENT_LENGTH, CONTENT_RANGE, CONTENT_TYPE, LOCATION};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::fs::File;
use tokio::io::AsyncReadExt;

const DRIVE_FOLDER_NAME: &str = "ClipDrive";
const SHARE_PLAYER_BASE: &str = "https://rleonrlg.github.io/clipdrive/#/v/";
/// 8 MiB chunk size (must be a multiple of 256 KiB for Google Drive Resumable Uploads)
const CHUNK_SIZE: usize = 8 * 1024 * 1024;

#[derive(Debug, Clone, Serialize)]
pub struct UploadedVideo {
    pub file_id: String,
    pub share_url: String,
    pub drive_view_url: String,
}

#[derive(Debug, Deserialize)]
struct DriveFileResponse {
    id: String,
}

#[derive(Debug, Deserialize)]
struct DriveListResponse {
    files: Vec<DriveFileResponse>,
}

async fn find_or_create_folder(
    client: &reqwest::Client,
    access_token: &str,
) -> Result<String, String> {
    let query = format!(
        "name = '{DRIVE_FOLDER_NAME}' and mimeType = 'application/vnd.google-apps.folder' and trashed = false"
    );
    let list_res = client
        .get("https://www.googleapis.com/drive/v3/files")
        .header(AUTHORIZATION, format!("Bearer {access_token}"))
        .query(&[("q", query.as_str()), ("fields", "files(id)")])
        .send()
        .await
        .map_err(|e| format!("Error consultando carpeta en Google Drive: {e}"))?;

    if list_res.status().is_success() {
        let data: DriveListResponse = list_res
            .json()
            .await
            .map_err(|e| format!("Respuesta inválida de Google Drive: {e}"))?;
        if let Some(existing) = data.files.first() {
            return Ok(existing.id.clone());
        }
    }

    let create_res = client
        .post("https://www.googleapis.com/drive/v3/files")
        .header(AUTHORIZATION, format!("Bearer {access_token}"))
        .json(&json!({
            "name": DRIVE_FOLDER_NAME,
            "mimeType": "application/vnd.google-apps.folder"
        }))
        .send()
        .await
        .map_err(|e| format!("Error creando carpeta ClipDrive en Drive: {e}"))?;

    if !create_res.status().is_success() {
        let text = create_res.text().await.unwrap_or_default();
        return Err(format!("No se pudo crear la carpeta en Drive: {text}"));
    }

    let created: DriveFileResponse = create_res
        .json()
        .await
        .map_err(|e| format!("Error leyendo ID de carpeta: {e}"))?;
    Ok(created.id)
}

async fn make_anyone_reader(
    client: &reqwest::Client,
    access_token: &str,
    file_id: &str,
) -> Result<(), String> {
    let url = format!("https://www.googleapis.com/drive/v3/files/{file_id}/permissions");
    let res = client
        .post(url)
        .header(AUTHORIZATION, format!("Bearer {access_token}"))
        .json(&json!({
            "role": "reader",
            "type": "anyone"
        }))
        .send()
        .await
        .map_err(|e| format!("Error configurando permiso público del video: {e}"))?;

    if !res.status().is_success() {
        let text = res.text().await.unwrap_or_default();
        return Err(format!("No se pudo habilitar el enlace compartible: {text}"));
    }
    Ok(())
}

/// Uploads a video file of arbitrary size to the user's Google Drive using the Resumable Upload API.
/// Only requires the minimal `https://www.googleapis.com/auth/drive.file` OAuth scope.
pub async fn upload_video_resumable(
    access_token: &str,
    file_path: &str,
    title: &str,
) -> Result<UploadedVideo, String> {
    let client = reqwest::Client::new();
    let folder_id = find_or_create_folder(&client, access_token).await?;

    let mut file = File::open(file_path)
        .await
        .map_err(|e| format!("No se pudo abrir el video local: {e}"))?;
    let total_size = file
        .metadata()
        .await
        .map_err(|e| format!("No se pudo leer el tamaño del archivo: {e}"))?
        .len();

    let safe_name = if title.ends_with(".mp4") {
        title.to_string()
    } else {
        format!("{title}.mp4")
    };

    // Step 1: initiate resumable upload session
    let init_res = client
        .post("https://www.googleapis.com/upload/drive/v3/files?uploadType=resumable")
        .header(AUTHORIZATION, format!("Bearer {access_token}"))
        .header("X-Upload-Content-Type", "video/mp4")
        .header("X-Upload-Content-Length", total_size.to_string())
        .json(&json!({
            "name": safe_name,
            "parents": [folder_id]
        }))
        .send()
        .await
        .map_err(|e| format!("Error iniciando subida reanudable a Drive: {e}"))?;

    if !init_res.status().is_success() {
        let text = init_res.text().await.unwrap_or_default();
        return Err(format!("Google Drive rechazó la sesión de subida: {text}"));
    }

    let upload_url = init_res
        .headers()
        .get(LOCATION)
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| "Google Drive no devolvió la URL de subida reanudable.".to_string())?
        .to_string();

    // Step 2: stream file in 8 MiB chunks
    let mut offset: u64 = 0;
    let mut buffer = vec![0u8; CHUNK_SIZE];
    let mut file_id: Option<String> = None;

    while offset < total_size {
        let bytes_read = file
            .read(&mut buffer)
            .await
            .map_err(|e| format!("Error leyendo bloque local de video: {e}"))?;
        if bytes_read == 0 {
            break;
        }
        let chunk = buffer[..bytes_read].to_vec();
        let end = offset + bytes_read as u64 - 1;
        let range_header = format!("bytes {offset}-{end}/{total_size}");

        let res = client
            .put(&upload_url)
            .header(CONTENT_TYPE, "video/mp4")
            .header(CONTENT_LENGTH, bytes_read.to_string())
            .header(CONTENT_RANGE, range_header)
            .body(chunk)
            .send()
            .await
            .map_err(|e| format!("Error subiendo bloque a Google Drive: {e}"))?;

        let status = res.status().as_u16();
        if status == 200 || status == 201 {
            let uploaded: DriveFileResponse = res
                .json()
                .await
                .map_err(|e| format!("Error leyendo metadata final de Drive: {e}"))?;
            file_id = Some(uploaded.id);
            break;
        } else if status != 308 {
            let text = res.text().await.unwrap_or_default();
            return Err(format!("Fallo durante subida (HTTP {status}): {text}"));
        }

        offset += bytes_read as u64;
    }

    let file_id = file_id.ok_or_else(|| "La subida terminó sin recibir ID de archivo.".to_string())?;
    make_anyone_reader(&client, access_token, &file_id).await?;

    let display_title = title.trim_end_matches(".mp4").trim();
    let encoded_title: String = url::form_urlencoded::byte_serialize(display_title.as_bytes()).collect();
    let share_url = if display_title.is_empty() {
        format!("{SHARE_PLAYER_BASE}{file_id}")
    } else {
        format!("{SHARE_PLAYER_BASE}{file_id}?title={encoded_title}")
    };
    let drive_view_url = format!("https://drive.google.com/file/d/{file_id}/view");

    Ok(UploadedVideo {
        file_id,
        share_url,
        drive_view_url,
    })
}
