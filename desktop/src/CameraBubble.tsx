import { useEffect, useRef, useState } from 'react';
import { getCurrentWindow } from '@tauri-apps/api/window';

export default function CameraBubble() {
  const videoRef = useRef<HTMLVideoElement | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    document.body.style.background = 'transparent';
    document.documentElement.style.background = 'transparent';
    document.body.style.overflow = 'hidden';

    let active = true;
    let stream: MediaStream | null = null;

    navigator.mediaDevices
      .getUserMedia({ video: { width: 480, height: 480, facingMode: 'user' }, audio: false })
      .then((s) => {
        if (!active) {
          s.getTracks().forEach((t) => t.stop());
          return;
        }
        stream = s;
        if (videoRef.current) {
          videoRef.current.srcObject = s;
        }
      })
      .catch((err) => {
        if (active) {
          setError(String(err));
        }
      });

    return () => {
      active = false;
      if (stream) {
        stream.getTracks().forEach((t) => t.stop());
      }
    };
  }, []);

  const handleMouseDown = () => {
    getCurrentWindow()
      .startDragging()
      .catch(() => {
        /* ignore outside Tauri */
      });
  };

  return (
    <div
      className="camera-bubble"
      onMouseDown={handleMouseDown}
      title="Arrastra para mover la burbuja de cámara"
    >
      {error ? (
        <div className="camera-bubble-error">Sin cámara</div>
      ) : (
        <video
          ref={videoRef}
          autoPlay
          playsInline
          muted
          className="camera-bubble-video"
        />
      )}
    </div>
  );
}
