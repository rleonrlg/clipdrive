import { useEffect, useState } from 'react';
import { emit } from '@tauri-apps/api/event';
import { invoke } from '@tauri-apps/api/core';

interface Point {
  x: number;
  y: number;
}

export default function AreaSelector() {
  const [start, setStart] = useState<Point | null>(null);
  const [current, setCurrent] = useState<Point | null>(null);

  useEffect(() => {
    document.body.style.background = 'transparent';
    document.documentElement.style.background = 'transparent';
    document.body.style.overflow = 'hidden';

    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        invoke('set_area_selector_visible', { visible: false }).catch(() => {});
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, []);

  const rect =
    start && current
      ? {
          x: Math.min(start.x, current.x),
          y: Math.min(start.y, current.y),
          width: Math.abs(current.x - start.x),
          height: Math.abs(current.y - start.y),
        }
      : null;

  const handleMouseDown = (e: React.MouseEvent) => {
    setStart({ x: e.clientX, y: e.clientY });
    setCurrent({ x: e.clientX, y: e.clientY });
  };

  const handleMouseMove = (e: React.MouseEvent) => {
    if (!start) return;
    setCurrent({ x: e.clientX, y: e.clientY });
  };

  const handleMouseUp = async () => {
    if (rect && rect.width >= 32 && rect.height >= 32) {
      const dpr = window.devicePixelRatio || 1;
      const payload = {
        x: Math.round((window.screenX + rect.x) * dpr),
        y: Math.round((window.screenY + rect.y) * dpr),
        width: Math.round(rect.width * dpr),
        height: Math.round(rect.height * dpr),
      };
      await emit('area-selected', payload).catch(() => {});
    }
    setStart(null);
    setCurrent(null);
    await invoke('set_area_selector_visible', { visible: false }).catch(() => {});
  };

  return (
    <div
      className="area-overlay"
      onMouseDown={handleMouseDown}
      onMouseMove={handleMouseMove}
      onMouseUp={handleMouseUp}
    >
      <div className="area-hint">
        Arrastra para elegir el área de grabación · Esc para cancelar
      </div>
      {rect && (
        <div
          className="area-selection"
          style={{
            left: rect.x,
            top: rect.y,
            width: rect.width,
            height: rect.height,
          }}
        >
          <span className="area-dims">
            {Math.round(rect.width)} × {Math.round(rect.height)}
          </span>
        </div>
      )}
    </div>
  );
}
