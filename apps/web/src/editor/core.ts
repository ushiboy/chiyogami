import init, { celToRgba, WasmEditor } from '../wasm/editor_wasm';

export { init as loadCore, WasmEditor };
export { celToPng } from '../wasm/editor_wasm';

interface Layer {
  id: string;
  name: string;
  visible: boolean;
  locked: boolean;
}

export function renderCel(pixels: Uint8Array, palette: Uint8Array): Uint8ClampedArray<ArrayBuffer> {
  return new Uint8ClampedArray(celToRgba(pixels, palette));
}

export function snapshot(editor: WasmEditor) {
  const layers: unknown = JSON.parse(editor.layers());
  if (
    !Array.isArray(layers) ||
    !layers.every(
      (layer): layer is Layer =>
        typeof layer?.id === 'string' &&
        typeof layer.name === 'string' &&
        typeof layer.visible === 'boolean' &&
        typeof layer.locked === 'boolean',
    )
  )
    throw new Error('Invalid layer data');
  const colors = editor.colors().toHex().match(/.{8}/g) ?? [];
  return { colors, revision: editor.revision(), canUndo: editor.canUndo(), canRedo: editor.canRedo(), layers };
}

export function paint(
  canvas: HTMLCanvasElement | null,
  editor: WasmEditor,
  x: number,
  y: number,
  width: number,
  height: number,
) {
  const context = canvas?.getContext('2d');
  if (!context) throw new Error('Canvas rendering is unavailable');
  const pixels = editor.rgba(x, y, width, height);
  const data =
    pixels.buffer instanceof ArrayBuffer
      ? new Uint8ClampedArray(pixels.buffer, pixels.byteOffset, pixels.length)
      : new Uint8ClampedArray(pixels);
  context.putImageData(new ImageData(data, width), x, y);
}
