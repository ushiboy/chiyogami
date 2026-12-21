import { celToPng } from '../editor/core';

const BYTE_MAX = 0xff;
const WASM_U32_MAX = 0xffff_ffff;
const BYTE_SCHEMA = { type: 'integer', minimum: 0, maximum: BYTE_MAX } as const;
const PREVIEW_CEL_INPUT_SCHEMA = {
  type: 'object',
  properties: {
    width: { type: 'integer', minimum: 1, maximum: WASM_U32_MAX, description: 'Width of the cel in pixels' },
    pixels: {
      type: 'array',
      items: BYTE_SCHEMA,
      description: 'Palette indices of the cel, row-major from the top-left',
    },
    palette: {
      type: 'array',
      items: { type: 'array', items: BYTE_SCHEMA, minItems: 4, maxItems: 4 },
      description: 'Palette entries as [r, g, b, a]',
    },
  },
  required: ['width', 'pixels', 'palette'],
} as const;

export const EDITOR_TOOLS: readonly WebMCP.ModelContextTool[] = [
  {
    name: 'preview_cel',
    description: 'Draw a cel as a PNG image to look at',
    inputSchema: PREVIEW_CEL_INPUT_SCHEMA,
    execute: ({ width, pixels, palette }) => {
      if (!isWholeUpTo(WASM_U32_MAX, width)) throw new RangeError(`width is a whole number up to ${WASM_U32_MAX}`);
      if (!Array.isArray(palette) || !palette.every((entry) => Array.isArray(entry) && entry.length === 4)) {
        throw new RangeError('palette entries are [r, g, b, a]');
      }
      const png = celToPng(width, toBytes(pixels), toBytes(palette.flat()));
      return { type: 'image', mimeType: 'image/png', data: png.toBase64() };
    },
  },
];

export function registerEditorTools(modelContext: WebMCP.ModelContext): () => void {
  const registration = new AbortController();
  for (const tool of EDITOR_TOOLS) {
    modelContext.registerTool(tool, { signal: registration.signal }).catch(console.error);
  }
  return () => registration.abort();
}

function toBytes(values: unknown): Uint8Array {
  if (!Array.isArray(values) || !values.every((value) => isWholeUpTo(BYTE_MAX, value))) {
    throw new RangeError(`values are integers from 0 to ${BYTE_MAX}`);
  }
  return Uint8Array.from(values);
}

function isWholeUpTo(max: number, value: unknown): value is number {
  return typeof value === 'number' && Number.isInteger(value) && value >= 0 && value <= max;
}
