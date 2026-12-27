import init, { readTools, WasmEditor } from '../wasm/editor_wasm';

export { init as loadCore, WasmEditor };

type ToolDefinition = Omit<WebMCP.ModelContextTool, 'execute'>;

export interface Layer {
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

export type ImageSummary = ReturnType<typeof listImages>[number];
export function listImages(editor: WasmEditor) {
  return editor.images().map((id) => ({
    id,
    name: editor.imageName(id),
    width: editor.width(id),
    height: editor.height(id),
    frameCount: editor.durations(id).length,
  }));
}

export function hexColors(editor: WasmEditor, image: string): string[] {
  return editor.colors(image).toHex().match(/.{8}/g) ?? [];
}

export function snapshot(editor: WasmEditor, image: string) {
  return {
    colors: hexColors(editor, image),
    frames: editor.frames(image),
    durationsMs: editor.durations(image),
    revision: editor.revision(),
    canUndo: editor.canUndo(),
    canRedo: editor.canRedo(),
    layers: parseList<Layer>('layer', editor.layers(image), {
      id: 'string',
      name: 'string',
      visible: 'boolean',
      locked: 'boolean',
    }),
    ranges: parseList<FrameRange>('range', editor.ranges(image), { name: 'string', from: 'string', to: 'string' }),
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
