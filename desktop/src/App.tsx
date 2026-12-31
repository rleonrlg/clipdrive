import { useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import {
  Camera,
  HardDrive,
  Mic,
  Monitor,
  Square,
  Video,
  Volume2,
  Circle,
  AppWindow,
} from 'lucide-react';

type CaptureMode = 'screen' | 'window' | 'camera';

interface RecordingResult {
  recording_id: string;
  mkv_path: string;
  mp4_path: string | null;
}

export default function App() {
  const [mode, setMode] = useState<CaptureMode>('screen');
  const [micEnabled, setMicEnabled] = useState(true);
  const [systemAudioEnabled, setSystemAudioEnabled] = useState(true);
  const [cameraEnabled, setCameraEnabled] = useState(true);
  const [fps, setFps] = useState(30);
  const [isRecording, setIsRecording] = useState(false);
  const [status, setStatus] = useState(
    'Listo para grabar sin límite de tiempo.'
  );

  const handleToggleRecord = async () => {
    try {
      if (!isRecording) {
        setStatus('Iniciando grabación con FFmpeg...');
        const id = await invoke<string>('start_recording', {
          options: {
            mode,
            mic_enabled: micEnabled,
            system_audio_enabled: systemAudioEnabled,
            camera_enabled: cameraEnabled,
            fps,
            title: `ClipDrive ${new Date().toLocaleString()}`,
          },
        });
        setIsRecording(true);
        setStatus(`Grabando (${id}) directo a disco local...`);
      } else {
        setStatus('Finalizando y preparando MP4...');
        const result = await invoke<RecordingResult>('stop_recording');
        setIsRecording(false);
        setStatus(
          `Guardado en: ${result.mp4_path || result.mkv_path}. Listo para subir a Google Drive.`
        );
      }
    } catch (err) {
      setIsRecording(false);
      setStatus(`Error: ${String(err)}`);
    }
  };

  return (
    <div className="shell">
      <header className="header">
        <div className="brand">
          <span className="brand-icon">
            <Video size={15} color="#fff" />
          </span>
          <span>ClipDrive</span>
        </div>
        <span className="badge">Sin límite</span>
      </header>

      <div className="card">
        <div className="section-label">Qué grabar</div>
        <div className="mode-grid">
          <button
            type="button"
            className={`mode-btn ${mode === 'screen' ? 'active' : ''}`}
            onClick={() => setMode('screen')}
            disabled={isRecording}
          >
            <Monitor size={18} />
            Pantalla
          </button>
          <button
            type="button"
            className={`mode-btn ${mode === 'window' ? 'active' : ''}`}
            onClick={() => setMode('window')}
            disabled={isRecording}
          >
            <AppWindow size={18} />
            Ventana
          </button>
          <button
            type="button"
            className={`mode-btn ${mode === 'camera' ? 'active' : ''}`}
            onClick={() => setMode('camera')}
            disabled={isRecording}
          >
            <Camera size={18} />
            Solo cámara
          </button>
        </div>
      </div>

      <div className="card">
        <div className="section-label">Audio y video</div>

        <div className="toggle-row">
          <span className="toggle-left">
            <Mic size={16} /> Micrófono
          </span>
          <button
            type="button"
            className={`switch ${micEnabled ? 'on' : ''}`}
            onClick={() => setMicEnabled((v) => !v)}
            disabled={isRecording}
            aria-label="Alternar micrófono"
          />
        </div>

        <div className="toggle-row">
          <span className="toggle-left">
            <Volume2 size={16} /> Audio del sistema
          </span>
          <button
            type="button"
            className={`switch ${systemAudioEnabled ? 'on' : ''}`}
            onClick={() => setSystemAudioEnabled((v) => !v)}
            disabled={isRecording}
            aria-label="Alternar audio del sistema"
          />
        </div>

        <div className="toggle-row">
          <span className="toggle-left">
            <Camera size={16} /> Burbuja de cámara
          </span>
          <button
            type="button"
            className={`switch ${cameraEnabled ? 'on' : ''}`}
            onClick={() => setCameraEnabled((v) => !v)}
            disabled={isRecording}
            aria-label="Alternar cámara"
          />
        </div>

        <select
          className="select"
          value={fps}
          onChange={(e) => setFps(Number(e.target.value))}
          disabled={isRecording}
        >
          <option value={30}>30 FPS (Estándar, archivos más livianos)</option>
          <option value={60}>60 FPS (Alta fluidez)</option>
        </select>
      </div>

      <div className="card">
        <div className="drive-row">
          <span className="toggle-left">
            <HardDrive size={15} /> Google Drive (drive.file)
          </span>
          <span className="badge">Pendiente OAuth</span>
        </div>
      </div>

      <button
        type="button"
        className={`record-btn ${isRecording ? 'stop' : ''}`}
        onClick={handleToggleRecord}
      >
        {isRecording ? (
          <>
            <Square size={16} fill="#fff" />
            Detener grabación
          </>
        ) : (
          <>
            <Circle size={15} fill="#fff" />
            Iniciar grabación
          </>
        )}
      </button>

      <div className="status-box">{status}</div>
    </div>
  );
}
