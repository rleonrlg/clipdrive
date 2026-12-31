pub mod gdrive;
pub mod recorder;

use recorder::{RecorderState, RecordingOptions, RecordingResult};
use std::sync::Mutex;
use tauri::State;

pub struct AppState {
    pub recorder: Mutex<RecorderState>,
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
async fn upload_to_drive(
    access_token: String,
    mp4_path: String,
    title: String,
) -> Result<gdrive::UploadedVideo, String> {
    gdrive::upload_video_resumable(&access_token, &mp4_path, &title).await
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .manage(AppState {
            recorder: Mutex::new(RecorderState::default()),
        })
        .invoke_handler(tauri::generate_handler![
            start_recording,
            stop_recording,
            upload_to_drive
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
