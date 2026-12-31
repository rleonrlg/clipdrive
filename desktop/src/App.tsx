import { useCallback, useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import {
  AppWindow,
  Camera,
  Check,
  Circle,
  Copy,
  Crop,
  ExternalLink,
  HardDrive,
  LogIn,
  LogOut,
  Mic,
  Monitor,
  RefreshCw,
  Settings,
  Square,
  Upload,
  Video,
  Volume2,
  AlertTriangle,
} from 'lucide-react';

type CaptureMode = 'screen' | 'window' | 'area' | 'camera';

interface CaptureArea {
  x: number;
  y: number;
  width: number;
  height: number;
}

interface RecordingResult {
  recording_id: string;
  mkv_path: string;
  mp4_path: string | null;
  size_bytes: number;
  error_detail: string | null;
}

interface UploadedVideo {
  file_id: string;
  share_url: string;
  drive_view_url: string;
}

interface FfmpegStatus {
  found: boolean;
  path: string | null;
  version: string | null;
  install_hint: string;
}

interface DeviceList {
  audio_inputs: string[];
  loopback_candidates: string[];
  video_inputs: string[];
}

interface AuthStatus {
  configured: boolean;
  connected: boolean;
  client_id_hint: string | null;
  has_client_secret: boolean;
  email: string | null;
  display_name: string | null;
  expires_at: number | null;
}

function formatSize(bytes: number): string {
  if (!bytes || bytes <= 0) return '0 B';
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

export default function App() {
  const [mode, setMode] = useState<CaptureMode>('screen');
  const [micEnabled, setMicEnabled] = useState(true);
  const [systemAudioEnabled, setSystemAudioEnabled] = useState(false);
  const [cameraBubbleEnabled, setCameraBubbleEnabled] = useState(false);
  const [autoUpload, setAutoUpload] = useState(true);
  const [fps, setFps] = useState(30);
  const [isRecording, setIsRecording] = useState(false);
  const [isUploading, setIsUploading] = useState(false);
  const [status, setStatus] = useState('Listo para grabar sin límite de tiempo.');

  // FFmpeg & devices
  const [ffmpeg, setFfmpeg] = useState<FfmpegStatus | null>(null);
  const [devices, setDevices] = useState<DeviceList>({
    audio_inputs: [],
    loopback_candidates: [],
    video_inputs: [],
  });
  const [windows, setWindows] = useState<string[]>([]);
  const [selectedMic, setSelectedMic] = useState('');
  const [selectedLoopback, setSelectedLoopback] = useState('');
  const [selectedVideo, setSelectedVideo] = useState('');
  const [selectedWindow, setSelectedWindow] = useState('');
  const [selectedArea, setSelectedArea] = useState<CaptureArea | null>(null);

  // Google OAuth
  const [auth, setAuth] = useState<AuthStatus | null>(null);
  const [showOAuthConfig, setShowOAuthConfig] = useState(false);
  const [clientIdInput, setClientIdInput] = useState('');
  const [clientSecretInput, setClientSecretInput] = useState('');
  const [authBusy, setAuthBusy] = useState(false);

  // Last recording & share link
  const [lastRecording, setLastRecording] = useState<RecordingResult | null>(null);
  const [lastTitle, setLastTitle] = useState('');
  const [shareUrl, setShareUrl] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);

  const refreshSystemState = useCallback(async () => {
    try {
      const [ff, authStat] = await Promise.all([
        invoke<FfmpegStatus>('check_ffmpeg'),
        invoke<AuthStatus>('auth_get_status'),
      ]);
      setFfmpeg(ff);
      setAuth(authStat);

      if (ff.found) {
        const dev = await invoke<DeviceList>('list_devices').catch(() => ({
          audio_inputs: [],
          loopback_candidates: [],
          video_inputs: [],
        }));
        setDevices(dev);
        setSelectedMic((prev) => prev || dev.audio_inputs[0] || '');
        setSelectedLoopback((prev) => {
          if (prev) return prev;
          if (dev.loopback_candidates.length > 0) {
            return dev.loopback_candidates[0];
          }
          return '';
        });
        setSelectedVideo((prev) => prev || dev.video_inputs[0] || '');
      }

      const wins = await invoke<string[]>('list_windows').catch(() => []);
      setWindows(wins);
      setSelectedWindow((prev) => prev || wins[0] || '');
    } catch {
      // Non-Tauri browser preview
    }
  }, []);

  useEffect(() => {
    refreshSystemState();

    const unlistenPromise = listen<CaptureArea>('area-selected', (event) => {
      setSelectedArea(event.payload);
      setMode('area');
      setStatus(
        `Área seleccionada: ${event.payload.width}×${event.payload.height} px (en ${event.payload.x}, ${event.payload.y}).`
      );
    });

    return () => {
      unlistenPromise.then((unlisten) => unlisten()).catch(() => {});
    };
  }, [refreshSystemState]);

  const handleToggleCameraBubble = async () => {
    const next = !cameraBubbleEnabled;
    setCameraBubbleEnabled(next);
    try {
      await invoke('set_camera_bubble_visible', { visible: next });
    } catch (err) {
      setCameraBubbleEnabled(!next);
      setStatus(`Error en burbuja de cámara: ${String(err)}`);
    }
  };

  const handleOpenAreaSelector = async () => {
    setMode('area');
    try {
      await invoke('set_area_selector_visible', { visible: true });
    } catch (err) {
      setStatus(`Error abriendo selector de área: ${String(err)}`);
    }
  };

  const handleRefreshWindows = async () => {
    try {
      const wins = await invoke<string[]>('list_windows');
      setWindows(wins);
      if (wins.length > 0 && !wins.includes(selectedWindow)) {
        setSelectedWindow(wins[0]);
      }
      setStatus(`${wins.length} ventana(s) detectadas.`);
    } catch (err) {
      setStatus(`Error listando ventanas: ${String(err)}`);
    }
  };

  const handleSaveClientConfig = async () => {
    try {
      setAuthBusy(true);
      const updated = await invoke<AuthStatus>('auth_save_client_config', {
        clientId: clientIdInput,
        clientSecret: clientSecretInput || null,
      });
      setAuth(updated);
      setShowOAuthConfig(false);
      setClientSecretInput('');
      setStatus('Google Desktop Client ID guardado en el almacén seguro.');
    } catch (err) {
      setStatus(`Error guardando Client ID: ${String(err)}`);
    } finally {
      setAuthBusy(false);
    }
  };

  const handleSignIn = async () => {
    try {
      setAuthBusy(true);
      setStatus('Abriendo navegador para autorizar Google Drive (scope drive.file)...');
      const updated = await invoke<AuthStatus>('auth_sign_in');
      setAuth(updated);
      setStatus(
        updated.email
          ? `Google Drive conectado como ${updated.email}.`
          : 'Google Drive conectado correctamente.'
      );
    } catch (err) {
      setStatus(`Error OAuth: ${String(err)}`);
    } finally {
      setAuthBusy(false);
    }
  };

  const handleSignOut = async () => {
    try {
      setAuthBusy(true);
      const updated = await invoke<AuthStatus>('auth_sign_out');
      setAuth(updated);
      setStatus('Sesión de Google Drive cerrada.');
    } catch (err) {
      setStatus(`Error cerrando sesión: ${String(err)}`);
    } finally {
      setAuthBusy(false);
    }
  };

  const copyShareUrl = async (url: string) => {
    try {
      await navigator.clipboard.writeText(url);
      setCopied(true);
      setTimeout(() => setCopied(false), 2500);
    } catch {
      setStatus(`Link listo (cópialo manualmente): ${url}`);
    }
  };

  const uploadVideo = async (mp4Path: string, title: string) => {
    setIsUploading(true);
    setStatus('Subiendo MP4 a Google Drive (Mi unidad/ClipDrive/)...');
    try {
      const uploaded = await invoke<UploadedVideo>('upload_recorded_video', {
        mp4Path,
        title,
      });
      setShareUrl(uploaded.share_url);
      await copyShareUrl(uploaded.share_url);
      setStatus('¡Listo! Video subido y enlace de ClipDrive copiado al portapapeles.');
    } catch (err) {
      setStatus(`Grabado localmente, pero falló la subida a Drive: ${String(err)}`);
    } finally {
      setIsUploading(false);
    }
  };

  const handleToggleRecord = async () => {
    try {
      if (!isRecording) {
        if (mode === 'area' && !selectedArea) {
          await handleOpenAreaSelector();
          return;
        }
        const nowTitle = `ClipDrive ${new Date().toISOString().slice(0, 16).replace('T', ' ')}`;
        setLastTitle(nowTitle);
        setShareUrl(null);
        setLastRecording(null);
        setStatus('Iniciando grabación con FFmpeg...');
        const id = await invoke<string>('start_recording', {
          options: {
            mode,
            mic_enabled: micEnabled,
            system_audio_enabled: systemAudioEnabled,
            camera_enabled: cameraBubbleEnabled,
            fps,
            title: nowTitle,
            mic_device: selectedMic || null,
            system_audio_device: selectedLoopback || null,
            video_device: selectedVideo || null,
            window_title: mode === 'window' ? selectedWindow || null : null,
            area: mode === 'area' ? selectedArea : null,
          },
        });
        setIsRecording(true);
        setStatus(`Grabando (${id}) directo a disco local...`);
      } else {
        setStatus('Finalizando y remuxeando a MP4...');
        const result = await invoke<RecordingResult>('stop_recording');
        setIsRecording(false);
        setLastRecording(result);

        if (!result.mp4_path) {
          setStatus(
            `Grabado en MKV (${formatSize(result.size_bytes)}). ${
              result.error_detail ? `Remux warning: ${result.error_detail}` : ''
            }`
          );
          return;
        }

        if (autoUpload && auth?.connected) {
          await uploadVideo(result.mp4_path, lastTitle || `ClipDrive ${result.recording_id}`);
        } else {
          setStatus(
            `Guardado (${formatSize(result.size_bytes)}): ${result.mp4_path}`
          );
        }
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
        <div className="header-actions">
          <span className={`badge ${ffmpeg?.found ? 'ok' : 'warn'}`}>
            {ffmpeg === null ? 'Comprobando...' : ffmpeg.found ? 'FFmpeg OK' : 'Sin FFmpeg'}
          </span>
          <button
            type="button"
            className="icon-btn"
            onClick={refreshSystemState}
            title="Refrescar dispositivos y estado"
            disabled={isRecording}
          >
            <RefreshCw size={13} />
          </button>
        </div>
      </header>

      {ffmpeg && !ffmpeg.found && (
        <div className="alert-box">
          <AlertTriangle size={14} />
          <span>{ffmpeg.install_hint}</span>
        </div>
      )}

      <div className="card">
        <div className="section-label">Qué grabar</div>
        <div className="mode-grid four">
          <button
            type="button"
            className={`mode-btn ${mode === 'screen' ? 'active' : ''}`}
            onClick={() => setMode('screen')}
            disabled={isRecording}
          >
            <Monitor size={17} />
            Pantalla
          </button>
          <button
            type="button"
            className={`mode-btn ${mode === 'window' ? 'active' : ''}`}
            onClick={() => {
              setMode('window');
              handleRefreshWindows();
            }}
            disabled={isRecording}
          >
            <AppWindow size={17} />
            Ventana
          </button>
          <button
            type="button"
            className={`mode-btn ${mode === 'area' ? 'active' : ''}`}
            onClick={handleOpenAreaSelector}
            disabled={isRecording}
          >
            <Crop size={17} />
            Área
          </button>
          <button
            type="button"
            className={`mode-btn ${mode === 'camera' ? 'active' : ''}`}
            onClick={() => setMode('camera')}
            disabled={isRecording}
          >
            <Camera size={17} />
            Cámara
          </button>
        </div>

        {mode === 'window' && (
          <div className="inline-row">
            <select
              className="select"
              value={selectedWindow}
              onChange={(e) => setSelectedWindow(e.target.value)}
              disabled={isRecording}
            >
              {windows.length === 0 ? (
                <option value="">No se detectaron ventanas abiertas</option>
              ) : (
                windows.map((w) => (
                  <option key={w} value={w}>
                    {w}
                  </option>
                ))
              )}
            </select>
            <button
              type="button"
              className="icon-btn"
              onClick={handleRefreshWindows}
              title="Actualizar ventanas"
              disabled={isRecording}
            >
              <RefreshCw size={13} />
            </button>
          </div>
        )}

        {mode === 'area' && (
          <div className="inline-row space">
            <span className="muted-sm">
              {selectedArea
                ? `${selectedArea.width}×${selectedArea.height} px (${selectedArea.x}, ${selectedArea.y})`
                : 'Sin área seleccionada todavía'}
            </span>
            <button
              type="button"
              className="pill-btn"
              onClick={handleOpenAreaSelector}
              disabled={isRecording}
            >
              Elegir área
            </button>
          </div>
        )}

        {mode === 'camera' && (
          <select
            className="select"
            value={selectedVideo}
            onChange={(e) => setSelectedVideo(e.target.value)}
            disabled={isRecording}
          >
            {devices.video_inputs.length === 0 ? (
              <option value="">Sin cámaras DirectShow detectadas</option>
            ) : (
              devices.video_inputs.map((v) => (
                <option key={v} value={v}>
                  {v}
                </option>
              ))
            )}
          </select>
        )}
      </div>

      <div className="card">
        <div className="section-label">Audio y cámara</div>

        <div className="toggle-row">
          <span className="toggle-left">
            <Mic size={15} /> Micrófono
          </span>
          <button
            type="button"
            className={`switch ${micEnabled ? 'on' : ''}`}
            onClick={() => setMicEnabled((v) => !v)}
            disabled={isRecording}
            aria-label="Alternar micrófono"
          />
        </div>
        {micEnabled && (
          <select
            className="select compact"
            value={selectedMic}
            onChange={(e) => setSelectedMic(e.target.value)}
            disabled={isRecording}
          >
            {devices.audio_inputs.length === 0 ? (
              <option value="">Sin micrófonos detectados</option>
            ) : (
              devices.audio_inputs.map((d) => (
                <option key={d} value={d}>
                  {d}
                </option>
              ))
            )}
          </select>
        )}

        <div className="toggle-row">
          <span className="toggle-left">
            <Volume2 size={15} /> Audio del sistema (Loopback)
          </span>
          <button
            type="button"
            className={`switch ${systemAudioEnabled ? 'on' : ''}`}
            onClick={() => setSystemAudioEnabled((v) => !v)}
            disabled={isRecording}
            aria-label="Alternar audio del sistema"
          />
        </div>
        {systemAudioEnabled && (
          <>
            <select
              className="select compact"
              value={selectedLoopback}
              onChange={(e) => setSelectedLoopback(e.target.value)}
              disabled={isRecording}
            >
              {devices.audio_inputs.length === 0 ? (
                <option value="">Sin dispositivo loopback detectado</option>
              ) : (
                <>
                  <option value="">Selecciona Mezcla estéreo / VB-Cable</option>
                  {devices.audio_inputs.map((d) => (
                    <option key={d} value={d}>
                      {d}
                    </option>
                  ))}
                </>
              )}
            </select>
            {devices.loopback_candidates.length === 0 && (
              <span className="hint-sm">
                Tip: habilita &ldquo;Mezcla estéreo&rdquo; en Windows o instala VB-Audio Virtual Cable para capturar el audio del sistema.
              </span>
            )}
          </>
        )}

        <div className="toggle-row">
          <span className="toggle-left">
            <Camera size={15} /> Burbuja de cámara flotante
          </span>
          <button
            type="button"
            className={`switch ${cameraBubbleEnabled ? 'on' : ''}`}
            onClick={handleToggleCameraBubble}
            aria-label="Alternar burbuja de cámara"
          />
        </div>

        <select
          className="select compact"
          value={fps}
          onChange={(e) => setFps(Number(e.target.value))}
          disabled={isRecording}
        >
          <option value={30}>30 FPS (Estándar, archivos livianos)</option>
          <option value={60}>60 FPS (Alta fluidez)</option>
        </select>
      </div>

      <div className="card">
        <div className="drive-row">
          <span className="toggle-left">
            <HardDrive size={15} /> Google Drive
          </span>
          <div className="drive-badges">
            <span className={`badge ${auth?.connected ? 'ok' : ''}`}>
              {auth?.connected
                ? auth.email || 'Conectado'
                : auth?.configured
                  ? 'Sin sesión'
                  : 'Sin Client ID'}
            </span>
            <button
              type="button"
              className="icon-btn"
              onClick={() => setShowOAuthConfig((v) => !v)}
              title="Configurar Google Desktop Client ID"
            >
              <Settings size={13} />
            </button>
          </div>
        </div>

        {showOAuthConfig && (
          <div className="oauth-form">
            <input
              className="input"
              placeholder="Google Desktop Client ID (.apps.googleusercontent.com)"
              value={clientIdInput}
              onChange={(e) => setClientIdInput(e.target.value)}
            />
            <input
              className="input"
              type="password"
              placeholder="Client Secret (opcional según configuración)"
              value={clientSecretInput}
              onChange={(e) => setClientSecretInput(e.target.value)}
            />
            <button
              type="button"
              className="pill-btn primary"
              onClick={handleSaveClientConfig}
              disabled={authBusy || !clientIdInput.trim()}
            >
              Guardar en almacén seguro
            </button>
          </div>
        )}

        <div className="drive-actions">
          {auth?.connected ? (
            <>
              <label className="check-label">
                <input
                  type="checkbox"
                  checked={autoUpload}
                  onChange={(e) => setAutoUpload(e.target.checked)}
                />
                Subir automáticamente al detener
              </label>
              <button
                type="button"
                className="pill-btn"
                onClick={handleSignOut}
                disabled={authBusy || isUploading}
              >
                <LogOut size={12} /> Salir
              </button>
            </>
          ) : (
            <button
              type="button"
              className="pill-btn primary full"
              onClick={() =>
                auth?.configured ? handleSignIn() : setShowOAuthConfig(true)
              }
              disabled={authBusy}
            >
              <LogIn size={13} />
              {auth?.configured
                ? 'Conectar Google Drive (OAuth 2.0)'
                : 'Configurar Client ID'}
            </button>
          )}
        </div>
      </div>

      <button
        type="button"
        className={`record-btn ${isRecording ? 'stop' : ''}`}
        onClick={handleToggleRecord}
        disabled={isUploading}
      >
        {isRecording ? (
          <>
            <Square size={15} fill="#fff" />
            Detener grabación
          </>
        ) : (
          <>
            <Circle size={14} fill="#fff" />
            Iniciar grabación
          </>
        )}
      </button>

      {shareUrl && (
        <div className="share-box">
          <div className="share-url">{shareUrl}</div>
          <div className="share-actions">
            <button
              type="button"
              className="pill-btn primary"
              onClick={() => copyShareUrl(shareUrl)}
            >
              {copied ? <Check size={12} /> : <Copy size={12} />}
              {copied ? 'Copiado' : 'Copiar link'}
            </button>
            <a
              className="pill-btn"
              href={shareUrl}
              target="_blank"
              rel="noreferrer"
            >
              <ExternalLink size={12} /> Abrir
            </a>
          </div>
        </div>
      )}

      {!shareUrl && lastRecording?.mp4_path && auth?.connected && !isUploading && (
        <button
          type="button"
          className="pill-btn primary full"
          onClick={() =>
            uploadVideo(
              lastRecording.mp4_path!,
              lastTitle || `ClipDrive ${lastRecording.recording_id}`
            )
          }
        >
          <Upload size={13} /> Subir última grabación a Drive
        </button>
      )}

      <div className="status-box">{status}</div>
    </div>
  );
}
