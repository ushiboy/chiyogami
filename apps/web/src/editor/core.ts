import init, { readTools, readWithoutProject, WasmEditor } from '../wasm/editor_wasm';

export { init as loadCore, readWithoutProject, WasmEditor };

export const NO_PROJECT = JSON.stringify({
  error: 'NoProject',
  message: 'the page has no project open; create or open one in the page first',
});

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

export type Asset = ReturnType<typeof listAssets>[number];
export function listAssets(editor: WasmEditor) {
  return [...listImages(editor), ...listMaps(editor)];
}

export function itemIds(editor: WasmEditor) {
  return [...editor.images(), ...editor.maps()];
}

export function listImages(editor: WasmEditor) {
  return editor.images().map((id) => {
    const [width, height, frameCount] = [editor.width(id), editor.height(id), editor.durations(id).length];
    const size = `${width} × ${height} px`;
    return {
      kind: 'image' as const,
      id,
      name: editor.itemName(id),
      width,
      height,
      frameCount,
      size,
      facts: `${size} · ${counted(frameCount, 'frame')}`,
      revision: editor.revision(),
      pixels: () => editor.frameRgba(id, 0),
    };
  });
}

export function listMaps(editor: WasmEditor) {
  return editor.maps().map((id) => {
    const [columns, rows, tileWidth, tileHeight] = editor.mapSize(id);
    const [width, height] = [columns * tileWidth, rows * tileHeight];
    const size = `${columns} × ${rows} tiles · ${width} × ${height} px`;
    return {
      kind: 'map' as const,
      id,
      name: editor.itemName(id),
      width,
      height,
      size,
      facts: size,
      revision: editor.revision(),
      pixels: () => editor.mapRgba(id, 0, 0, columns, rows),
    };
  });
}

export function counted(count: number, noun: string) {
  return `${count} ${noun}${count === 1 ? '' : 's'}`;
}

export function hexColors(editor: WasmEditor, image: string): string[] {
  return editor.colors(image).toHex().match(/.{8}/g) ?? [];
}

export function itemSnapshot(editor: WasmEditor, item: string) {
  return {
    revision: editor.revision(),
    canUndo: editor.canUndo(),
    canRedo: editor.canRedo(),
    layers: parseList<Layer>('layer', editor.layers(item), {
      id: 'string',
      name: 'string',
      visible: 'boolean',
      locked: 'boolean',
    }),
  };
}

export function snapshot(editor: WasmEditor, image: string) {
  const [width, height] = editor.copySize(image);
  return {
    ...itemSnapshot(editor, image),
    copySize: width ? { width, height } : undefined,
    colors: hexColors(editor, image),
    frames: editor.frames(image),
    durationsMs: editor.durations(image),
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
