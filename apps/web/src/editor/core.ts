import init, { celToRgba } from '../wasm/editor_wasm';

export { init as loadCore };

export function renderCel(pixels: Uint8Array, palette: Uint8Array): Uint8ClampedArray<ArrayBuffer> {
  return new Uint8ClampedArray(celToRgba(pixels, palette));
}
