# ClipDrive

Grabadora de pantalla local para **Windows** tipo **Loom**, con **tiempo de grabación ilimitado**, captura de **micrófono + audio del sistema**, opción de **cámara flotante**, almacenamiento en el **Google Drive propio de cada usuario** (`$0` en nube) y un **reproductor web compartible gratuito**.

## Arquitectura

```text
clipdrive/
├── desktop/                # App de escritorio Windows (Tauri 2 + Rust + React/TS + FFmpeg)
│   ├── src/                # UI (pre-grabación, barra de control, cámara, biblioteca)
│   └── src-tauri/src/      # Motor de grabación (FFmpeg), disco local y Google Drive API
├── web/                    # Reproductor web tipo Loom gratuito (React + Vite + TS)
└── .github/workflows/
    ├── deploy-web.yml      # Publica /web gratis en GitHub Pages
    └── build-windows.yml   # Compila el instalador .exe / .msi en windows-latest
```

### ¿Cómo funciona sin costo de servidor?
1. **Grabación local ilimitada:** la app de Windows codifica en tiempo real directo a disco (`%LOCALAPPDATA%\ClipDrive\recordings\*.mkv`) y al detener hace `remux` instantáneo a `.mp4` sin recodificar.
2. **Almacenamiento en tu Google Drive:** mediante OAuth 2.0 con el permiso mínimo `drive.file` (la app solo accede a los archivos que ella misma crea), sube el video con **Resumable Upload API** (archivos de hasta 5 TB y reanudación ante cortes de red) a `Mi unidad / ClipDrive/`.
3. **Link compartible tipo Loom:** al terminar, habilita *"Cualquier persona con el enlace (lector)"* y copia automáticamente el enlace:
   ```text
   https://rleonrlg.github.io/clipdrive/#/v/{FILE_ID}
   ```
4. **Reproductor web gratuito:** `/web` se aloja gratis en GitHub Pages y reproduce el video embebido de Google Drive con una interfaz limpia al estilo Loom.

## Configuración de Google OAuth (para la app Windows)

1. Crea un proyecto en [Google Cloud Console](https://console.cloud.google.com/).
2. Habilita **Google Drive API**.
3. Configura la **Pantalla de consentimiento OAuth** con el scope `https://www.googleapis.com/auth/drive.file`.
4. Crea un **ID de cliente OAuth** de tipo **Aplicación de escritorio (Desktop app)**.
5. Configura el `CLIENT_ID` en la app (`desktop/src-tauri` o variables de entorno `CLIPDRIVE_GOOGLE_CLIENT_ID`).

## Desarrollo local

### Reproductor Web (`/web`)
```bash
cd web
npm install
npm run dev
```

### App Windows (`/desktop`)
Requiere Node.js 20+, Rust y [FFmpeg](https://ffmpeg.org/) en el `PATH` (o incluido como *sidecar*).
```bash
cd desktop
npm install
npm run tauri dev
```

## Compilación de instalador Windows (`.exe` / `.msi`)
En GitHub, ve a la pestaña **Actions → Build Windows Installer → Run workflow** (o publica un tag `v0.1.0`). El instalador se subirá como artefacto descargable.

## Estado actual (Fase 1)
- [x] Estructura monorepo (`/desktop`, `/web`, workflows de CI/CD)
- [x] Reproductor web gratuito tipo Loom con soporte para links `#/v/{FILE_ID}`
- [x] Base de app Windows Tauri 2 + comandos Rust para FFmpeg y Google Drive Resumable Upload
- [ ] Integración completa de OAuth loopback en vivo + burbuja de cámara *always-on-top*
- [ ] Selector de ventana/área personalizada, pausa/reanudación y atajos globales
- [ ] Cola offline con reintentos automáticos
