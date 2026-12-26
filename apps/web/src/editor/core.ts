import init, { readTools, WasmEditor } from '../wasm/editor_wasm';

export { init as loadCore, WasmEditor };

type ToolDefinition = Omit<WebMCP.ModelContextTool, 'execute'>;

interface Layer {
  id: string;
  name: string;
  visible: boolean;
  locked: boolean;
}

export function readToolDefinitions(): ToolDefinition[] {
  const tools: unknown = JSON.parse(readTools());
  if (
    !Array.isArray(tools) ||
    !tools.every(
      (tool): tool is ToolDefinition => typeof tool?.name === 'string' && typeof tool.description === 'string',
    )
  )
    throw new Error('Invalid tool data');
  return tools;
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
  return {
    colors,
    frames: editor.frames(),
    revision: editor.revision(),
    canUndo: editor.canUndo(),
    canRedo: editor.canRedo(),
    layers,
  };
}

export function paint(
  canvas: HTMLCanvasElement | null,
  editor: WasmEditor,
  frame: number,
  x: number,
  y: number,
  width: number,
  height: number,
) {
  const context = canvas?.getContext('2d');
  if (!context) throw new Error('Canvas rendering is unavailable');
  const pixels = editor.rgba(frame, x, y, width, height);
  const data =
    pixels.buffer instanceof ArrayBuffer
      ? new Uint8ClampedArray(pixels.buffer, pixels.byteOffset, pixels.length)
      : new Uint8ClampedArray(pixels);
  context.putImageData(new ImageData(data, width), x, y);
}
