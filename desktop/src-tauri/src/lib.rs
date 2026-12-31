pub mod auth;
pub mod gdrive;
pub mod recorder;
pub mod wasapi_loopback;

use auth::AuthStatus;
use recorder::{DeviceList, FfmpegStatus, RecorderState, RecordingOptions, RecordingResult};
use std::sync::Mutex;
use tauri::{Manager, State};

pub struct AppState {
    pub recorder: Mutex<RecorderState>,
}

#[tauri::command]
fn check_ffmpeg() -> FfmpegStatus {
    recorder::check_ffmpeg()
}

#[tauri::command]
fn list_devices() -> Result<DeviceList, String> {
    recorder::list_devices()
}

#[tauri::command]
fn list_windows() -> Result<Vec<String>, String> {
    recorder::list_windows()
}

#[tauri::command]
fn start_recording(
    state: State<'_, AppState>,
    options: RecordingOptions,
) -> Result<String, String> {
    let mut recorder = state
        .recorder
        .lock()
        .map_err(|_| "No se pudo bloquear el estado del grabador.".to_string())?;
    recorder.start(options)
}

#[tauri::command]
fn stop_recording(state: State<'_, AppState>) -> Result<RecordingResult, String> {
    let mut recorder = state
        .recorder
        .lock()
        .map_err(|_| "No se pudo bloquear el estado del grabador.".to_string())?;
    recorder.stop()
}

#[tauri::command]
fn auth_get_status() -> AuthStatus {
    auth::get_status()
}

#[tauri::command]
fn auth_save_client_config(
    client_id: String,
    client_secret: Option<String>,
) -> Result<AuthStatus, String> {
    auth::save_client_config(client_id, client_secret)
}

#[tauri::command]
async fn auth_sign_in() -> Result<AuthStatus, String> {
    auth::sign_in_loopback().await
}

#[tauri::command]
fn auth_sign_out() -> Result<AuthStatus, String> {
    auth::sign_out()
}

#[tauri::command]
async fn upload_recorded_video(
    mp4_path: String,
    title: String,
) -> Result<gdrive::UploadedVideo, String> {
    let access_token = auth::get_valid_access_token().await?;
    gdrive::upload_video_resumable(&access_token, &mp4_path, &title).await
}

#[tauri::command]
async fn upload_to_drive(
    access_token: String,
    mp4_path: String,
    title: String,
) -> Result<gdrive::UploadedVideo, String> {
    gdrive::upload_video_resumable(&access_token, &mp4_path, &title).await
}

#[tauri::command]
fn set_camera_bubble_visible(app: tauri::AppHandle, visible: bool) -> Result<(), String> {
    let Some(win) = app.get_webview_window("camera") else {
        return Err("No se encontró la ventana de burbuja de cámara.".to_string());
    };
    if visible {
        win.show().map_err(|e| format!("Error mostrando cámara: {e}"))?;
        let _ = win.set_always_on_top(true);
    } else {
        win.hide().map_err(|e| format!("Error ocultando cámara: {e}"))?;
    }
    Ok(())
}

#[tauri::command]
fn set_area_selector_visible(app: tauri::AppHandle, visible: bool) -> Result<(), String> {
    let Some(win) = app.get_webview_window("area") else {
        return Err("No se encontró la ventana de selección de área.".to_string());
    };
    if visible {
        win.show().map_err(|e| format!("Error mostrando selector de área: {e}"))?;
        let _ = win.set_always_on_top(true);
        let _ = win.set_focus();
    } else {
        win.hide().map_err(|e| format!("Error ocultando selector de área: {e}"))?;
    }
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .manage(AppState {
            recorder: Mutex::new(RecorderState::default()),
        })
        .invoke_handler(tauri::generate_handler![
            check_ffmpeg,
            list_devices,
            list_windows,
            start_recording,
            stop_recording,
            auth_get_status,
            auth_save_client_config,
            auth_sign_in,
            auth_sign_out,
            upload_recorded_video,
            upload_to_drive,
            set_camera_bubble_visible,
            set_area_selector_visible
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
