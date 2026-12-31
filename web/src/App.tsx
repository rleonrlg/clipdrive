import { useEffect, useMemo, useState } from 'react';
import {
  Check,
  Copy,
  Download,
  ExternalLink,
  HardDrive,
  Infinity as InfinityIcon,
  Link2,
  Play,
  ShieldCheck,
  Video,
} from 'lucide-react';

interface RouteState {
  videoId: string | null;
  title: string;
}

function extractDriveFileId(input: string): string | null {
  const trimmed = input.trim();
  if (!trimmed) return null;

  // Match standard Google Drive share links: /file/d/<ID>/ or ?id=<ID>
  const pathMatch = trimmed.match(/\/file\/d\/([a-zA-Z0-9_-]{10,})/);
  if (pathMatch) return pathMatch[1];

  const queryMatch = trimmed.match(/[?&]id=([a-zA-Z0-9_-]{10,})/);
  if (queryMatch) return queryMatch[1];

  // Accept raw Drive file ID
  if (/^[a-zA-Z0-9_-]{15,}$/.test(trimmed)) return trimmed;

  return null;
}

function parseHash(): RouteState {
  const raw = window.location.hash.replace(/^#/, '');
  const [pathPart, queryPart] = raw.split('?');
  const match = pathPart.match(/^\/v\/([a-zA-Z0-9_-]+)/);
  const params = new URLSearchParams(queryPart || '');
  return {
    videoId: match ? match[1] : null,
    title: params.get('title')?.trim() || 'Grabación de ClipDrive',
  };
}

export default function App() {
  const [route, setRoute] = useState<RouteState>(() => parseHash());
  const [driveInput, setDriveInput] = useState('');
  const [error, setError] = useState('');
  const [copied, setCopied] = useState(false);

  useEffect(() => {
    const onHashChange = () => setRoute(parseHash());
    window.addEventListener('hashchange', onHashChange);
    return () => window.removeEventListener('hashchange', onHashChange);
  }, []);

  useEffect(() => {
    document.title = route.videoId
      ? `${route.title} — ClipDrive`
      : 'ClipDrive — Reproductor de video tipo Loom gratis';
  }, [route]);

  const shareUrl = useMemo(() => {
    if (!route.videoId) return window.location.href;
    const base = window.location.href.split('#')[0];
    const params = new URLSearchParams();
    if (route.title && route.title !== 'Grabación de ClipDrive') {
      params.set('title', route.title);
    }
    const qs = params.toString();
    return `${base}#/v/${route.videoId}${qs ? `?${qs}` : ''}`;
  }, [route]);

  const handleCopy = async () => {
    try {
      await navigator.clipboard.writeText(shareUrl);
      setCopied(true);
      setTimeout(() => setCopied(false), 2000);
    } catch {
      window.prompt('Copia este enlace:', shareUrl);
    }
  };

  const handleOpenVideo = (e: React.FormEvent) => {
    e.preventDefault();
    const id = extractDriveFileId(driveInput);
    if (!id) {
      setError('Pega un enlace válido de Google Drive o un ID de archivo.');
      return;
    }
    setError('');
    window.location.hash = `#/v/${id}`;
  };

  return (
    <div className="app">
      <header className="topbar">
        <a className="brand" href="#/">
          <span className="brand-dot" aria-hidden="true">
            <Video size={16} color="#fff" />
          </span>
          <span>ClipDrive</span>
        </a>

        <div className="topbar-actions">
          {route.videoId ? (
            <>
              <button
                type="button"
                className={`btn ${copied ? 'btn-success' : 'btn-primary'}`}
                onClick={handleCopy}
              >
                {copied ? <Check size={15} /> : <Copy size={15} />}
                {copied ? 'Enlace copiado' : 'Copiar link'}
              </button>
              <a
                className="btn"
                href={`https://drive.google.com/uc?export=download&id=${route.videoId}`}
                target="_blank"
                rel="noreferrer"
              >
                <Download size={15} />
                Descargar
              </a>
            </>
          ) : (
            <a
              className="btn"
              href="https://github.com/rleonrlg/clipdrive"
              target="_blank"
              rel="noreferrer"
            >
              <ExternalLink size={15} />
              GitHub
            </a>
          )}
        </div>
      </header>

      <main className="main">
        {route.videoId ? (
          <section>
            <div className="watch-header">
              <div>
                <h1 className="video-title">{route.title}</h1>
                <div className="video-meta">
                  <span className="pill">
                    <HardDrive size={12} />
                    Alojado en Google Drive
                  </span>
                  <span>Reproducción compartida vía ClipDrive</span>
                </div>
              </div>
              <a
                className="btn"
                href={`https://drive.google.com/file/d/${route.videoId}/view`}
                target="_blank"
                rel="noreferrer"
              >
                <ExternalLink size={14} />
                Abrir en Drive
              </a>
            </div>

            <div className="player-shell">
              <iframe
                src={`https://drive.google.com/file/d/${route.videoId}/preview`}
                allow="autoplay; fullscreen"
                allowFullScreen
                title={route.title}
              />
            </div>

            <div className="notice">
              <span>
                ¿El video se acaba de subir? Google Drive puede tardar unos
                segundos o minutos en procesar la vista previa HD. Mientras
                tanto puedes usar el botón <strong>Descargar</strong>.
              </span>
              <span style={{ opacity: 0.75 }}>ID: {route.videoId}</span>
            </div>
          </section>
        ) : (
          <section className="hero">
            <span className="pill">
              <InfinityIcon size={13} />
              Sin límite de tiempo · Almacenamiento $0
            </span>
            <h1>Tus grabaciones de pantalla, compartidas al instante</h1>
            <p>
              ClipDrive graba pantalla, cámara, micrófono y audio del sistema
              localmente en Windows, guarda el archivo en tu propio Google Drive
              y genera un enlace limpio tipo Loom.
            </p>

            <form className="open-card" onSubmit={handleOpenVideo}>
              <label htmlFor="drive-url">
                Previsualizar un video de Google Drive en modo ClipDrive
              </label>
              <div className="open-row">
                <input
                  id="drive-url"
                  className="input"
                  type="text"
                  placeholder="https://drive.google.com/file/d/.../view"
                  value={driveInput}
                  onChange={(e) => setDriveInput(e.target.value)}
                />
                <button type="submit" className="btn btn-primary">
                  <Play size={15} />
                  Abrir reproductor
                </button>
              </div>
              {error && (
                <p
                  style={{
                    color: '#fca5a5',
                    fontSize: 13,
                    margin: '10px 0 0',
                  }}
                >
                  {error}
                </p>
              )}
            </form>

            <div className="features">
              <div className="feature-card">
                <InfinityIcon size={18} color="#a78bfa" />
                <h3>Sin límite de duración</h3>
                <p>
                  Graba directo a disco en tu PC con Windows y remuxea a MP4 sin
                  llenar la memoria RAM.
                </p>
              </div>
              <div className="feature-card">
                <ShieldCheck size={18} color="#34d399" />
                <h3>Privado en tu Drive</h3>
                <p>
                  Cada usuario usa su propio Google Drive con el permiso mínimo{' '}
                  <code>drive.file</code>.
                </p>
              </div>
              <div className="feature-card">
                <Link2 size={18} color="#60a5fa" />
                <h3>Links gratis tipo Loom</h3>
                <p>
                  Este reproductor web es estático y gratuito, sin servidor ni
                  costos de ancho de banda.
                </p>
              </div>
            </div>
          </section>
        )}
      </main>

      <footer className="footer">
        ClipDrive — Alternativa local gratuita a Loom con Google Drive
      </footer>
    </div>
  );
}
