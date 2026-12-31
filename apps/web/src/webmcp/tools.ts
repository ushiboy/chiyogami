import { readToolDefinitions, readWithoutProject, type WasmEditor } from '../editor/core';

const NO_PROJECT = JSON.stringify({
  error: 'NoProject',
  message: 'the page has no project open; create or open one in the page first',
});

/**
 * The tools the page offers through WebMCP and the bridge. Each call reads the project `current` gives at that time.
 * A refusal is returned with `isError`, because Chrome does not pass a thrown error on to the caller.
 */
export function editorTools(current: () => WasmEditor | null): readonly WebMCP.ModelContextTool[] {
  return readToolDefinitions().map((definition) => ({
    ...definition,
    execute: (input) => {
      const call = [definition.name, JSON.stringify(input, exactNumber)] as const;
      const [isError, text, png] = current()?.read(...call) ?? readWithoutProject(...call) ?? [true, NO_PROJECT];
      const image = png ? [{ type: 'image', mimeType: 'image/png', data: png.toBase64() }] : [];
      return { content: [...image, { type: 'text', text }], isError };
    },
  }));
}

export function registerEditorTools(
  modelContext: WebMCP.ModelContext,
  tools: readonly WebMCP.ModelContextTool[],
): () => void {
  const registration = new AbortController();
  for (const tool of tools) {
    modelContext.registerTool(tool, { signal: registration.signal }).catch(console.error);
  }
  return () => registration.abort();
}

function exactNumber(_key: string, value: unknown): unknown {
  const isLostInJson = typeof value === 'bigint' || (typeof value === 'number' && !Number.isFinite(value));
  return isLostInJson ? String(value) : value;
}
