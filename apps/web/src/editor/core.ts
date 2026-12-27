import init, { readTools, WasmEditor } from '../wasm/editor_wasm';

export { init as loadCore, WasmEditor };

type ToolDefinition = Omit<WebMCP.ModelContextTool, 'execute'>;

interface Layer {
  id: string;
  name: string;
  visible: boolean;
  locked: boolean;
}

export interface FrameRange {
  name: string;
  from: string;
  to: string;
}

export function readToolDefinitions() {
  return parseList<ToolDefinition>('tool', readTools(), { name: 'string', description: 'string' });
}

export function snapshot(editor: WasmEditor) {
  const colors = editor.colors().toHex().match(/.{8}/g) ?? [];
  return {
    colors,
    frames: editor.frames(),
    durationsMs: editor.durations(),
    revision: editor.revision(),
    canUndo: editor.canUndo(),
    canRedo: editor.canRedo(),
    layers: parseList<Layer>('layer', editor.layers(), {
      id: 'string',
      name: 'string',
      visible: 'boolean',
      locked: 'boolean',
    }),
    ranges: parseList<FrameRange>('range', editor.ranges(), { name: 'string', from: 'string', to: 'string' }),
  };
}

export function paint(canvas: HTMLCanvasElement | null, pixels: Uint8Array, x: number, y: number, width: number) {
  const context = canvas?.getContext('2d');
  if (!context) throw new Error('Canvas rendering is unavailable');
  const data =
    pixels.buffer instanceof ArrayBuffer
      ? new Uint8ClampedArray(pixels.buffer, pixels.byteOffset, pixels.length)
      : new Uint8ClampedArray(pixels);
  context.putImageData(new ImageData(data, width), x, y);
}

function parseList<T>(kind: string, json: string, types: { [Key in keyof T]?: 'string' | 'boolean' }): T[] {
  const list: unknown = JSON.parse(json);
  if (
    !Array.isArray(list) ||
    !list.every((entry): entry is T => Object.entries(types).every(([key, type]) => typeof entry?.[key] === type))
  )
    throw new Error(`Invalid ${kind} data`);
  return list;
}
