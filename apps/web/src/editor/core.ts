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
