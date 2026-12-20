import { renderCel } from '../editor/core';

const BYTE_SCHEMA = { type: 'integer', minimum: 0, maximum: 255 } as const;
const RENDER_CEL_INPUT_SCHEMA = {
  type: 'object',
  properties: {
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
  required: ['pixels', 'palette'],
} as const;

export function registerEditorTools(modelContext: WebMCP.ModelContext): () => void {
  const registration = new AbortController();
  modelContext
    .registerTool(
      {
        name: 'render_cel',
        description: "Turn a cel's palette indices into RGBA bytes, four per pixel",
        inputSchema: RENDER_CEL_INPUT_SCHEMA,
        execute: ({ pixels, palette }) => {
          if (!palette.every((entry) => entry.length === 4)) throw new RangeError('palette entries are [r, g, b, a]');
          return Array.from(renderCel(toBytes(pixels), toBytes(palette.flat())));
        },
      },
      { signal: registration.signal },
    )
    .catch(console.error);
  return () => registration.abort();
}

function toBytes(values: readonly number[]): Uint8Array {
  if (!values.every((value) => Number.isInteger(value) && value >= 0 && value <= 255)) {
    throw new RangeError('values are integers from 0 to 255');
  }
  return Uint8Array.from(values);
}
