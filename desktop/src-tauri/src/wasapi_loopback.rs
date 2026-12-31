use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

#[derive(Debug, Clone, Default)]
pub struct OutputDevices {
    pub names: Vec<String>,
    pub default_name: Option<String>,
}

pub struct LoopbackCapture {
    stop_tx: Option<mpsc::Sender<()>>,
    handle: Option<JoinHandle<u64>>,
    pub wav_path: PathBuf,
}

impl LoopbackCapture {
    pub fn stop(mut self) -> (PathBuf, u64) {
        if let Some(tx) = self.stop_tx.take() {
            let _ = tx.send(());
        }
        let samples = self
            .handle
            .take()
            .and_then(|h| h.join().ok())
            .unwrap_or(0);
        (self.wav_path, samples)
    }
}

#[cfg(target_os = "windows")]
pub fn list_output_devices() -> OutputDevices {
    use cpal::traits::{DeviceTrait, HostTrait};

    let host = cpal::default_host();
    let default_name = host.default_output_device().and_then(|d| d.name().ok());
    let mut names = Vec::new();

    if let Ok(devices) = host.output_devices() {
        for dev in devices {
            if let Ok(name) = dev.name() {
                let trimmed = name.trim().to_string();
                if !trimmed.is_empty() && !names.contains(&trimmed) {
                    names.push(trimmed);
                }
            }
        }
    }

    OutputDevices {
        names,
        default_name,
    }
}

#[cfg(not(target_os = "windows"))]
pub fn list_output_devices() -> OutputDevices {
    OutputDevices::default()
}

#[cfg(target_os = "windows")]
pub fn start_loopback_capture(
    device_name: Option<String>,
    wav_path: PathBuf,
) -> Result<LoopbackCapture, String> {
    let (ready_tx, ready_rx) = mpsc::channel::<Result<(), String>>();
    let (stop_tx, stop_rx) = mpsc::channel::<()>();
    let wav_clone = wav_path.clone();

    let handle = std::thread::spawn(move || -> u64 {
        use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
        use cpal::SampleFormat;

        let host = cpal::default_host();

        let selected_device = if let Some(ref wanted) = device_name {
            let wanted_trimmed = wanted.trim();
            if !wanted_trimmed.is_empty() {
                host.output_devices().ok().and_then(|mut iter| {
                    iter.find(|d| d.name().map(|n| n.trim() == wanted_trimmed).unwrap_or(false))
                })
            } else {
                None
            }
        } else {
            None
        }
        .or_else(|| host.default_output_device());

        let Some(device) = selected_device else {
            let _ = ready_tx.send(Err("No se encontró ninguna salida de audio WASAPI.".to_string()));
            return 0;
        };

        // CRITICAL for WASAPI loopback: always query default_output_config() on the output device.
        let supported_config = match device.default_output_config() {
            Ok(c) => c,
            Err(e) => {
                let _ = ready_tx.send(Err(format!(
                    "No se pudo leer la configuración de salida de audio: {e}"
                )));
                return 0;
            }
        };

        let sample_format = supported_config.sample_format();
        let channels = supported_config.channels();
        let sample_rate = supported_config.sample_rate().0;
        let stream_config: cpal::StreamConfig = supported_config.into();

        let spec = hound::WavSpec {
            channels,
            sample_rate,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };

        let writer = match hound::WavWriter::create(&wav_clone, spec) {
            Ok(w) => Arc::new(Mutex::new(Some(w))),
            Err(e) => {
                let _ = ready_tx.send(Err(format!(
                    "No se pudo crear archivo WAV para audio del sistema: {e}"
                )));
                return 0;
            }
        };

        let sample_count = Arc::new(AtomicU64::new(0));
        let err_fn = |err| {
            eprintln!("WASAPI loopback stream error: {err}");
        };

        let stream_result = match sample_format {
            SampleFormat::F32 => {
                let w = Arc::clone(&writer);
                let cnt = Arc::clone(&sample_count);
                device.build_input_stream(
                    &stream_config,
                    move |data: &[f32], _: &cpal::InputCallbackInfo| {
                        if let Ok(mut guard) = w.lock() {
                            if let Some(ref mut wav) = *guard {
                                for &s in data {
                                    let clamped = s.clamp(-1.0, 1.0);
                                    let pcm = (clamped * i16::MAX as f32) as i16;
                                    let _ = wav.write_sample(pcm);
                                }
                                cnt.fetch_add(data.len() as u64, Ordering::Relaxed);
                            }
                        }
                    },
                    err_fn,
                    None,
                )
            }
            SampleFormat::I16 => {
                let w = Arc::clone(&writer);
                let cnt = Arc::clone(&sample_count);
                device.build_input_stream(
                    &stream_config,
                    move |data: &[i16], _: &cpal::InputCallbackInfo| {
                        if let Ok(mut guard) = w.lock() {
                            if let Some(ref mut wav) = *guard {
                                for &s in data {
                                    let _ = wav.write_sample(s);
                                }
                                cnt.fetch_add(data.len() as u64, Ordering::Relaxed);
                            }
                        }
                    },
                    err_fn,
                    None,
                )
            }
            SampleFormat::U16 => {
                let w = Arc::clone(&writer);
                let cnt = Arc::clone(&sample_count);
                device.build_input_stream(
                    &stream_config,
                    move |data: &[u16], _: &cpal::InputCallbackInfo| {
                        if let Ok(mut guard) = w.lock() {
                            if let Some(ref mut wav) = *guard {
                                for &s in data {
                                    let pcm = (s as i32 - 32768) as i16;
                                    let _ = wav.write_sample(pcm);
                                }
                                cnt.fetch_add(data.len() as u64, Ordering::Relaxed);
                            }
                        }
                    },
                    err_fn,
                    None,
                )
            }
            other => {
                let _ = ready_tx.send(Err(format!(
                    "Formato de audio de salida no soportado: {other:?}"
                )));
                return 0;
            }
        };

        let stream = match stream_result {
            Ok(s) => s,
            Err(e) => {
                let _ = ready_tx.send(Err(format!(
                    "No se pudo iniciar la captura WASAPI Loopback: {e}"
                )));
                return 0;
            }
        };

        if let Err(e) = stream.play() {
            let _ = ready_tx.send(Err(format!(
                "No se pudo reproducir/leer el stream WASAPI Loopback: {e}"
            )));
            return 0;
        }

        let _ = ready_tx.send(Ok(()));

        // Block until stop signal arrives from stop_recording()
        let _ = stop_rx.recv();

        drop(stream);
        if let Ok(mut guard) = writer.lock() {
            if let Some(wav) = guard.take() {
                let _ = wav.finalize();
            }
        }

        sample_count.load(Ordering::Relaxed)
    });

    match ready_rx.recv() {
        Ok(Ok(())) => Ok(LoopbackCapture {
            stop_tx: Some(stop_tx),
            handle: Some(handle),
            wav_path,
        }),
        Ok(Err(e)) => {
            let _ = handle.join();
            Err(e)
        }
        Err(_) => {
            let _ = handle.join();
            Err("El hilo de captura WASAPI Loopback finalizó inesperadamente.".to_string())
        }
    }
}

#[cfg(not(target_os = "windows"))]
pub fn start_loopback_capture(
    _device_name: Option<String>,
    _wav_path: PathBuf,
) -> Result<LoopbackCapture, String> {
    Err("La captura WASAPI Loopback solo está disponible en Windows.".to_string())
}
