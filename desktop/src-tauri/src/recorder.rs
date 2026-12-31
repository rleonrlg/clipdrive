use crate::wasapi_loopback::{self, LoopbackCapture};
use chrono::Utc;
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Deserialize)]
pub struct CaptureArea {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RecordingOptions {
    pub mode: String, // "screen" | "window" | "area" | "camera"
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
    pub video_device: Option<String>,
    #[serde(default)]
    pub window_title: Option<String>,
    #[serde(default)]
    pub area: Option<CaptureArea>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RecordingResult {
    pub recording_id: String,
    pub mkv_path: String,
    pub mp4_path: Option<String>,
    pub size_bytes: u64,
    pub error_detail: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct FfmpegStatus {
    pub found: bool,
    pub path: Option<String>,
    pub version: Option<String>,
    pub install_hint: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct DeviceList {
    pub audio_inputs: Vec<String>,
    pub loopback_candidates: Vec<String>,
    pub system_outputs: Vec<String>,
    pub default_system_output: Option<String>,
    pub video_inputs: Vec<String>,
}

#[derive(Default)]
pub struct RecorderState {
    active_child: Option<Child>,
    active_loopback: Option<LoopbackCapture>,
    active_has_mic: bool,
    active_id: Option<String>,
    active_mkv: Option<PathBuf>,
    active_log: Option<PathBuf>,
    active_ffmpeg: Option<String>,
}

fn apply_no_window(cmd: &mut Command) {
    #[cfg(target_os = "windows")]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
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

fn find_ffmpeg_in_winget() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        let local_app = std::env::var("LOCALAPPDATA").ok()?;
        let packages = Path::new(&local_app).join("Microsoft").join("WinGet").join("Packages");
        if !packages.is_dir() {
            return None;
        }
        let entries = std::fs::read_dir(packages).ok()?;
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_lowercase();
            if name.contains("ffmpeg") {
                if let Some(found) = walk_for_ffmpeg(&entry.path(), 4) {
                    return Some(found);
                }
            }
        }
    }
    None
}

#[cfg(target_os = "windows")]
fn walk_for_ffmpeg(dir: &Path, depth: u8) -> Option<PathBuf> {
    if depth == 0 {
        return None;
    }
    let entries = std::fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_file() {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if name.eq_ignore_ascii_case("ffmpeg.exe") {
                return Some(p);
            }
        } else if p.is_dir() {
            if let Some(found) = walk_for_ffmpeg(&p, depth - 1) {
                return Some(found);
            }
        }
    }
    None
}

/// Resolves FFmpeg path: sidecar next to app exe -> PATH -> common Windows install paths.
pub fn resolve_ffmpeg_path() -> Option<String> {
    // 1. Check sidecar next to executable
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let candidates = [
                dir.join("ffmpeg.exe"),
                dir.join("ffmpeg"),
                dir.join("binaries").join("ffmpeg.exe"),
                dir.join("ffmpeg-x86_64-pc-windows-msvc.exe"),
            ];
            for c in candidates {
                if c.is_file() {
                    return Some(c.to_string_lossy().to_string());
                }
            }
        }
    }

    // 2. Check PATH
    let mut probe = Command::new("ffmpeg");
    probe.arg("-version").stdout(Stdio::null()).stderr(Stdio::null());
    apply_no_window(&mut probe);
    if probe.status().map(|s| s.success()).unwrap_or(false) {
        return Some("ffmpeg".to_string());
    }

    // 3. Common Windows installation paths
    #[cfg(target_os = "windows")]
    {
        let static_paths = [
            r"C:\ffmpeg\bin\ffmpeg.exe",
            r"C:\Program Files\ffmpeg\bin\ffmpeg.exe",
            r"C:\Program Files (x86)\ffmpeg\bin\ffmpeg.exe",
        ];
        for sp in static_paths {
            let p = Path::new(sp);
            if p.is_file() {
                return Some(p.to_string_lossy().to_string());
            }
        }
        if let Some(wg) = find_ffmpeg_in_winget() {
            return Some(wg.to_string_lossy().to_string());
        }
    }

    None
}

pub fn check_ffmpeg() -> FfmpegStatus {
    let install_hint =
        "Instala FFmpeg ejecutando en PowerShell: winget install Gyan.FFmpeg (o coloca ffmpeg.exe junto a ClipDrive.exe)."
            .to_string();

    let Some(ffmpeg_path) = resolve_ffmpeg_path() else {
        return FfmpegStatus {
            found: false,
            path: None,
            version: None,
            install_hint,
        };
    };

    let mut cmd = Command::new(&ffmpeg_path);
    cmd.arg("-version").stdout(Stdio::piped()).stderr(Stdio::null());
    apply_no_window(&mut cmd);

    let version = cmd.output().ok().and_then(|out| {
        let s = String::from_utf8_lossy(&out.stdout);
        s.lines().next().map(|l| l.trim().to_string())
    });

    FfmpegStatus {
        found: true,
        path: Some(ffmpeg_path),
        version,
        install_hint,
    }
}

fn is_loopback_name(name: &str) -> bool {
    let l = name.to_lowercase();
    l.contains("stereo mix")
        || l.contains("mezcla estéreo")
        || l.contains("mezcla estereo")
        || l.contains("virtual-audio-capturer")
        || l.contains("cable output")
        || l.contains("voicemeeter")
        || l.contains("loopback")
        || l.contains("what u hear")
}

/// Lists DirectShow audio/video input devices AND all real Windows WASAPI audio output devices.
pub fn list_devices() -> Result<DeviceList, String> {
    let outputs = wasapi_loopback::list_output_devices();

    #[cfg(not(target_os = "windows"))]
    {
        return Ok(DeviceList {
            audio_inputs: vec![],
            loopback_candidates: vec![],
            system_outputs: outputs.names,
            default_system_output: outputs.default_name,
            video_inputs: vec![],
        });
    }

    #[cfg(target_os = "windows")]
    {
        let ffmpeg = resolve_ffmpeg_path().ok_or_else(|| {
            "FFmpeg no encontrado. Instala FFmpeg con: winget install Gyan.FFmpeg".to_string()
        })?;

        let mut cmd = Command::new(&ffmpeg);
        cmd.args(["-hide_banner", "-list_devices", "true", "-f", "dshow", "-i", "dummy"])
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        apply_no_window(&mut cmd);

        let output = cmd
            .output()
            .map_err(|e| format!("No se pudo listar dispositivos con FFmpeg: {e}"))?;
        let stderr = String::from_utf8_lossy(&output.stderr);

        let mut audio_inputs = Vec::new();
        let mut loopback_candidates = Vec::new();
        let mut video_inputs = Vec::new();
        let mut section = "";

        for line in stderr.lines() {
            let trimmed = line.trim();
            if trimmed.contains("DirectShow video devices") {
                section = "video";
                continue;
            }
            if trimmed.contains("DirectShow audio devices") {
                section = "audio";
                continue;
            }
            if trimmed.contains("Alternative name") {
                continue;
            }
            // Match FFmpeg >= 5 style: `"Name" (audio)` / `"Name" (video)`
            if let Some(start) = trimmed.find('"') {
                if let Some(end_rel) = trimmed[start + 1..].find('"') {
                    let name = trimmed[start + 1..start + 1 + end_rel].trim().to_string();
                    if name.is_empty() {
                        continue;
                    }
                    let is_audio = trimmed.contains("(audio)") || section == "audio";
                    let is_video = trimmed.contains("(video)") || section == "video";
                    if is_audio && !trimmed.contains("(video)") {
                        if is_loopback_name(&name) && !loopback_candidates.contains(&name) {
                            loopback_candidates.push(name.clone());
                        }
                        if !audio_inputs.contains(&name) {
                            audio_inputs.push(name);
                        }
                    } else if is_video && !video_inputs.contains(&name) {
                        video_inputs.push(name);
                    }
                }
            }
        }

        Ok(DeviceList {
            audio_inputs,
            loopback_candidates,
            system_outputs: outputs.names,
            default_system_output: outputs.default_name,
            video_inputs,
        })
    }
}

/// Lists visible top-level window titles (Windows) so the user can pick a window to record.
pub fn list_windows() -> Result<Vec<String>, String> {
    #[cfg(not(target_os = "windows"))]
    {
        return Ok(vec![]);
    }

    #[cfg(target_os = "windows")]
    {
        let script = r#"Get-Process | Where-Object { $_.MainWindowTitle -ne '' -and $_.MainWindowTitle -ne 'ClipDrive' } | Select-Object -ExpandProperty MainWindowTitle -Unique | Sort-Object"#;
        let mut cmd = Command::new("powershell");
        cmd.args(["-NoProfile", "-NonInteractive", "-Command", script])
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        apply_no_window(&mut cmd);

        let output = cmd
            .output()
            .map_err(|e| format!("No se pudo enumerar las ventanas abiertas: {e}"))?;
        let stdout = String::from_utf8_lossy(&output.stdout);
        let titles = stdout
            .lines()
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty())
            .collect();
        Ok(titles)
    }
}

fn read_last_log_lines(log_path: &Path) -> Option<String> {
    let content = std::fs::read_to_string(log_path).ok()?;
    let lines: Vec<&str> = content.lines().filter(|l| !l.trim().is_empty()).collect();
    if lines.is_empty() {
        return None;
    }
    let start = lines.len().saturating_sub(4);
    Some(lines[start..].join(" | "))
}

impl RecorderState {
    /// Starts an unlimited-duration FFmpeg recording directly to an MKV file on disk.
    /// MKV is crash-resilient: if the PC or app stops unexpectedly, recorded frames remain playable.
    pub fn start(&mut self, options: RecordingOptions) -> Result<String, String> {
        if self.active_child.is_some() {
            return Err("Ya hay una grabación en curso.".to_string());
        }

        let ffmpeg = resolve_ffmpeg_path().ok_or_else(|| {
            "No se encontró FFmpeg. Instálalo con: winget install Gyan.FFmpeg".to_string()
        })?;

        let id = Utc::now().format("%Y%m%d_%H%M%S").to_string();
        let dir = recordings_dir()?;
        let mkv_path = dir.join(format!("clipdrive_{id}.mkv"));
        let log_path = dir.join(format!("clipdrive_{id}.log"));
        let fps = options.fps.clamp(15, 60);

        let log_file = File::create(&log_path)
            .map_err(|e| format!("No se pudo crear el archivo de log de FFmpeg: {e}"))?;

        let mut cmd = Command::new(&ffmpeg);
        cmd.arg("-y")
            .arg("-hide_banner")
            .arg("-loglevel")
            .arg("warning");

        let mut audio_inputs_count: u8 = 0;
        let mut loopback_capture: Option<LoopbackCapture> = None;

        #[cfg(target_os = "windows")]
        {
            match options.mode.as_str() {
                "window" => {
                    let target = options
                        .window_title
                        .as_deref()
                        .map(|t| t.trim())
                        .filter(|t| !t.is_empty())
                        .map(|t| format!("title={t}"))
                        .unwrap_or_else(|| "desktop".to_string());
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
                }
                "area" => {
                    if let Some(area) = &options.area {
                        let w = (area.width.max(64) / 2) * 2;
                        let h = (area.height.max(64) / 2) * 2;
                        cmd.args([
                            "-f",
                            "gdigrab",
                            "-framerate",
                            &fps.to_string(),
                            "-draw_mouse",
                            "1",
                            "-offset_x",
                            &area.x.to_string(),
                            "-offset_y",
                            &area.y.to_string(),
                            "-video_size",
                            &format!("{w}x{h}"),
                            "-i",
                            "desktop",
                        ]);
                    } else {
                        cmd.args([
                            "-f",
                            "gdigrab",
                            "-framerate",
                            &fps.to_string(),
                            "-draw_mouse",
                            "1",
                            "-i",
                            "desktop",
                        ]);
                    }
                }
                "camera" => {
                    let cam = options
                        .video_device
                        .as_deref()
                        .map(|d| d.trim())
                        .filter(|d| !d.is_empty())
                        .ok_or_else(|| "Selecciona una cámara antes de grabar en modo Solo cámara.".to_string())?;
                    cmd.args([
                        "-f",
                        "dshow",
                        "-framerate",
                        &fps.to_string(),
                        "-i",
                        &format!("video={cam}"),
                    ]);
                }
                _ => {
                    cmd.args([
                        "-f",
                        "gdigrab",
                        "-framerate",
                        &fps.to_string(),
                        "-draw_mouse",
                        "1",
                        "-i",
                        "desktop",
                    ]);
                }
            }

            if options.mic_enabled {
                if let Some(mic) = options
                    .mic_device
                    .as_deref()
                    .map(|s| s.trim())
                    .filter(|s| !s.is_empty())
                {
                    let spec = if mic.starts_with("audio=") {
                        mic.to_string()
                    } else {
                        format!("audio={mic}")
                    };
                    cmd.args(["-f", "dshow", "-i", &spec]);
                    audio_inputs_count += 1;
                } else {
                    return Err(
                        "Micrófono activo pero no hay dispositivo seleccionado. Recarga la lista de dispositivos."
                            .to_string(),
                    );
                }
            }

            if options.system_audio_enabled {
                // Native Windows WASAPI Loopback capture to synchronized sidecar WAV
                let wav_path = dir.join(format!("clipdrive_{id}_sys.wav"));
                let capture = wasapi_loopback::start_loopback_capture(
                    options.system_audio_device.clone(),
                    wav_path,
                )?;
                loopback_capture = Some(capture);
            }
        }

        #[cfg(not(target_os = "windows"))]
        {
            let _ = audio_inputs_count;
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
            // Ensure even dimensions even when grabbing odd-sized windows
            "-vf",
            "scale=trunc(iw/2)*2:trunc(ih/2)*2",
        ]);

        if audio_inputs_count == 2 {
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
        } else if audio_inputs_count == 1 {
            cmd.args(["-c:a", "aac", "-b:a", "160k", "-ar", "48000"]);
        }

        cmd.arg(&mkv_path)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::from(log_file));
        apply_no_window(&mut cmd);

        let mut child = cmd
            .spawn()
            .map_err(|e| format!("No se pudo iniciar FFmpeg ({ffmpeg}): {e}"))?;

        // Quick sanity check: did FFmpeg exit immediately due to bad device/window?
        std::thread::sleep(std::time::Duration::from_millis(350));
        if let Ok(Some(exit_status)) = child.try_wait() {
            if let Some(cap) = loopback_capture.take() {
                let (wav, _) = cap.stop();
                let _ = std::fs::remove_file(wav);
            }
            let detail = read_last_log_lines(&log_path)
                .unwrap_or_else(|| format!("FFmpeg salió con código {exit_status}."));
            return Err(format!("Error iniciando captura: {detail}"));
        }

        self.active_child = Some(child);
        self.active_loopback = loopback_capture;
        self.active_has_mic = audio_inputs_count > 0;
        self.active_id = Some(id.clone());
        self.active_mkv = Some(mkv_path);
        self.active_log = Some(log_path);
        self.active_ffmpeg = Some(ffmpeg);
        Ok(id)
    }

    /// Gracefully stops FFmpeg by sending 'q' to stdin and remuxes MKV -> MP4 (faststart) without re-encoding.
    pub fn stop(&mut self) -> Result<RecordingResult, String> {
        let mut child = self
            .active_child
            .take()
            .ok_or_else(|| "No hay ninguna grabación activa.".to_string())?;
        let id = self.active_id.take().unwrap_or_default();
        let has_mic = self.active_has_mic;
        self.active_has_mic = false;
        let loopback = self.active_loopback.take();
        let mkv_path = self
            .active_mkv
            .take()
            .ok_or_else(|| "No se encontró el archivo de grabación.".to_string())?;
        let log_path = self.active_log.take();
        let ffmpeg = self
            .active_ffmpeg
            .take()
            .or_else(resolve_ffmpeg_path)
            .unwrap_or_else(|| "ffmpeg".to_string());

        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(b"q\n");
            let _ = stdin.flush();
        }
        let _ = child.wait();

        // Stop WASAPI loopback capture AFTER FFmpeg finishes writing the MKV
        let sys_wav = loopback.map(|cap| cap.stop());
        let valid_sys_wav = sys_wav.as_ref().and_then(|(p, samples)| {
            if *samples > 0 && p.is_file() {
                Some(p.as_path())
            } else {
                None
            }
        });

        let mp4_path = mkv_path.with_extension("mp4");
        let mut remux_cmd = Command::new(&ffmpeg);
        remux_cmd
            .args(["-y", "-hide_banner", "-loglevel", "error", "-i"])
            .arg(&mkv_path);

        if let Some(wav) = valid_sys_wav {
            remux_cmd.arg("-i").arg(wav);
            if has_mic {
                remux_cmd.args([
                    "-filter_complex",
                    "[0:a][1:a]amix=inputs=2:duration=longest:dropout_transition=0[aout]",
                    "-map",
                    "0:v",
                    "-map",
                    "[aout]",
                ]);
            } else {
                remux_cmd.args(["-map", "0:v", "-map", "1:a"]);
            }
            remux_cmd.args([
                "-c:v",
                "copy",
                "-c:a",
                "aac",
                "-b:a",
                "160k",
                "-ar",
                "48000",
                "-movflags",
                "+faststart",
            ]);
        } else {
            remux_cmd.args(["-c", "copy", "-movflags", "+faststart"]);
        }

        remux_cmd.arg(&mp4_path);
        apply_no_window(&mut remux_cmd);

        let remux_output = remux_cmd.output();

        // Clean up temporary WASAPI WAV file after muxing
        if let Some((wav_path, _)) = sys_wav {
            let _ = std::fs::remove_file(wav_path);
        }
        let (final_mp4, error_detail) = match remux_output {
            Ok(out) if out.status.success() => (Some(mp4_path.to_string_lossy().to_string()), None),
            Ok(out) => {
                let err_txt = String::from_utf8_lossy(&out.stderr).trim().to_string();
                let detail = if !err_txt.is_empty() {
                    Some(err_txt)
                } else {
                    log_path.as_deref().and_then(read_last_log_lines)
                };
                (None, detail)
            }
            Err(e) => (None, Some(format!("Fallo ejecutando remux FFmpeg: {e}"))),
        };

        let size_bytes = final_mp4
            .as_ref()
            .and_then(|p| std::fs::metadata(p).ok())
            .or_else(|| std::fs::metadata(&mkv_path).ok())
            .map(|m| m.len())
            .unwrap_or(0);

        Ok(RecordingResult {
            recording_id: id,
            mkv_path: mkv_path.to_string_lossy().to_string(),
            mp4_path: final_mp4,
            size_bytes,
            error_detail,
        })
    }
}
