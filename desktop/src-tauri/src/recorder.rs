use chrono::Utc;
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};

#[derive(Debug, Clone, Deserialize)]
pub struct RecordingOptions {
    pub mode: String, // "screen" | "window" | "camera"
    pub mic_enabled: bool,
    pub system_audio_enabled: bool,
    pub camera_enabled: bool,
    pub fps: u32,
    pub title: String,
    #[serde(default)]
    pub mic_device: Option<String>,
    #[serde(default)]
    pub system_audio_device: Option<String>,
    #[serde(default)]
    pub window_title: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RecordingResult {
    pub recording_id: String,
    pub mkv_path: String,
    pub mp4_path: Option<String>,
}

#[derive(Default)]
pub struct RecorderState {
    active_child: Option<Child>,
    active_id: Option<String>,
    active_mkv: Option<PathBuf>,
}

fn recordings_dir() -> Result<PathBuf, String> {
    let base = ProjectDirs::from("com", "rleonrlg", "ClipDrive")
        .map(|d| d.data_local_dir().to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));
    let dir = base.join("recordings");
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("No se pudo crear la carpeta de grabaciones: {e}"))?;
    Ok(dir)
}

impl RecorderState {
    /// Starts an unlimited-duration FFmpeg recording directly to an MKV file on disk.
    /// MKV is crash-resilient: if the PC or app stops unexpectedly, recorded frames remain playable.
    pub fn start(&mut self, options: RecordingOptions) -> Result<String, String> {
        if self.active_child.is_some() {
            return Err("Ya hay una grabación en curso.".to_string());
        }

        let id = Utc::now().format("%Y%m%d_%H%M%S").to_string();
        let mkv_path = recordings_dir()?.join(format!("clipdrive_{id}.mkv"));
        let fps = options.fps.clamp(15, 60);

        let mut cmd = Command::new("ffmpeg");
        cmd.arg("-y")
            .arg("-hide_banner")
            .arg("-loglevel")
            .arg("warning");

        // Video capture input (Windows gdigrab; Linux x11grab fallback for dev testing)
        #[cfg(target_os = "windows")]
        {
            let target = match options.mode.as_str() {
                "window" => options
                    .window_title
                    .as_deref()
                    .map(|t| format!("title={t}"))
                    .unwrap_or_else(|| "desktop".to_string()),
                _ => "desktop".to_string(),
            };
            cmd.args([
                "-f",
                "gdigrab",
                "-framerate",
                &fps.to_string(),
                "-draw_mouse",
                "1",
                "-i",
                &target,
            ]);

            if options.mic_enabled {
                let mic = options
                    .mic_device
                    .as_deref()
                    .unwrap_or("audio=Microphone");
                cmd.args(["-f", "dshow", "-i", mic]);
            }

            if options.system_audio_enabled {
                // Uses virtual/loopback device name (Phase 2 replaces with native WASAPI loopback capture)
                let loopback = options
                    .system_audio_device
                    .as_deref()
                    .unwrap_or("audio=virtual-audio-capturer");
                cmd.args(["-f", "dshow", "-i", loopback]);
            }
        }

        #[cfg(not(target_os = "windows"))]
        {
            cmd.args([
                "-f",
                "x11grab",
                "-framerate",
                &fps.to_string(),
                "-i",
                ":0.0",
            ]);
        }

        // Encode efficiently to disk with zero in-memory buffering
        cmd.args([
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-crf",
            "23",
            "-pix_fmt",
            "yuv420p",
        ]);

        if options.mic_enabled && options.system_audio_enabled {
            #[cfg(target_os = "windows")]
            cmd.args([
                "-filter_complex",
                "[1:a][2:a]amix=inputs=2:duration=longest:dropout_transition=0[aout]",
                "-map",
                "0:v",
                "-map",
                "[aout]",
                "-c:a",
                "aac",
                "-b:a",
                "160k",
                "-ar",
                "48000",
            ]);
        } else if options.mic_enabled || options.system_audio_enabled {
            #[cfg(target_os = "windows")]
            cmd.args(["-c:a", "aac", "-b:a", "160k", "-ar", "48000"]);
        }

        cmd.arg(&mkv_path)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());

        let child = cmd.spawn().map_err(|e| {
            format!("No se pudo iniciar FFmpeg. Verifica que ffmpeg esté instalado en PATH: {e}")
        })?;

        self.active_child = Some(child);
        self.active_id = Some(id.clone());
        self.active_mkv = Some(mkv_path);
        Ok(id)
    }

    /// Gracefully stops FFmpeg by sending 'q' to stdin and remuxes MKV -> MP4 (faststart) without re-encoding.
    pub fn stop(&mut self) -> Result<RecordingResult, String> {
        let mut child = self
            .active_child
            .take()
            .ok_or_else(|| "No hay ninguna grabación activa.".to_string())?;
        let id = self.active_id.take().unwrap_or_default();
        let mkv_path = self
            .active_mkv
            .take()
            .ok_or_else(|| "No se encontró el archivo de grabación.".to_string())?;

        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(b"q\n");
            let _ = stdin.flush();
        }
        let _ = child.wait();

        let mp4_path = mkv_path.with_extension("mp4");
        let remux_status = Command::new("ffmpeg")
            .args(["-y", "-hide_banner", "-loglevel", "error", "-i"])
            .arg(&mkv_path)
            .args(["-c", "copy", "-movflags", "+faststart"])
            .arg(&mp4_path)
            .status();

        let final_mp4 = match remux_status {
            Ok(s) if s.success() => Some(mp4_path.to_string_lossy().to_string()),
            _ => None,
        };

        Ok(RecordingResult {
            recording_id: id,
            mkv_path: mkv_path.to_string_lossy().to_string(),
            mp4_path: final_mp4,
        })
    }
}
