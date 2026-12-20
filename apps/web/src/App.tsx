import { useEffect, useRef } from 'react';

import { loadCore, renderCel } from './editor/core';

const SPRITE_SIZE_PX = 8;
const ZOOM = 32;
// oxfmt-ignore
const SPRITE = new Uint8Array([
  0, 0, 1, 1, 1, 1, 0, 0,
  0, 1, 2, 2, 2, 2, 1, 0,
  1, 2, 3, 2, 2, 3, 2, 1,
  1, 2, 2, 2, 2, 2, 2, 1,
  1, 2, 3, 2, 2, 3, 2, 1,
  1, 2, 2, 3, 3, 2, 2, 1,
  0, 1, 2, 2, 2, 2, 1, 0,
  0, 0, 1, 1, 1, 1, 0, 0,
]);
// oxfmt-ignore
const PALETTE = new Uint8Array([
  0x00, 0x00, 0x00, 0x00,
  0x1d, 0x2b, 0x53, 0xff,
  0xff, 0xcc, 0xaa, 0xff,
  0x7e, 0x25, 0x53, 0xff,
]);

export function App() {
  const canvasRef = useRef<HTMLCanvasElement>(null);

  useEffect(() => {
    let isCancelled = false;
    loadCore()
      .then(() => {
        const context = canvasRef.current?.getContext('2d');
        if (isCancelled || !context) return;
        context.putImageData(new ImageData(renderCel(SPRITE, PALETTE), SPRITE_SIZE_PX), 0, 0);
      })
      .catch(console.error);
    return () => {
      isCancelled = true;
    };
  }, []);

  return (
    <main>
      <h1>chiyogami</h1>
      <canvas
        ref={canvasRef}
        aria-label="Sprite"
        width={SPRITE_SIZE_PX}
        height={SPRITE_SIZE_PX}
        style={{ width: SPRITE_SIZE_PX * ZOOM, height: SPRITE_SIZE_PX * ZOOM, imageRendering: 'pixelated' }}
      />
    </main>
  );
}
