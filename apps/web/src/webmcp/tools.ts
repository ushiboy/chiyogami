import type { RunTool, ToolResult } from '../bridge/connectBridge';
import type { Answer, Autosave } from '../editor/autosave';
import { NO_PROJECT, readToolDefinitions, readWithoutProject, WasmEditor } from '../editor/core';

type CurrentEditor = () => WasmEditor | null;

/**
 * The tools the page offers through WebMCP, which only read. Each call reads the project `current` gives at that time.
 * A refusal is returned with `isError`, because Chrome does not pass a thrown error on to the caller.
 */
export function editorTools(current: CurrentEditor): readonly WebMCP.ModelContextTool[] {
  return readToolDefinitions().map((definition) => ({
    ...definition,
    execute: (input) => read(current, definition.name, JSON.stringify(input, exactNumber)),
  }));
}

/**
 * Runs the calls of chiyogami-mcp: the tools of {@link editorTools}, what it asks for its tools that use files, and every other one as an edit through `save`.
 * `give_project` answers with the JSON of the project at `expected_revision`, and `replace_project` puts `project` in its place.
 */
export function bridgeTools(current: CurrentEditor, save: Autosave): RunTool {
  const reading = new Set(readToolDefinitions().map(({ name }) => name));
  function answerTo(name: string, input: string, signal: AbortSignal) {
    if (name === 'give_project') return give(current(), input);
    if (name === 'replace_project') return replace(save, input, signal);
    return save.edit(name, input, signal);
  }
  return async (name, input, signal) => {
    if (reading.has(name)) return read(current, name, input);
    const [isError, text] = await answerTo(name, input, signal);
    return { content: [{ type: 'text', text }], isError };
  };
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

function read(current: CurrentEditor, name: string, input: string): ToolResult {
  const [isError, text, png] = current()?.read(name, input) ?? readWithoutProject(name, input) ?? [true, NO_PROJECT];
  const image = png ? [{ type: 'image', mimeType: 'image/png', data: png.toBase64() }] : [];
  return { content: [...image, { type: 'text', text }], isError };
}

function give(editor: WasmEditor | null, input: string): Answer {
  if (!editor) return [true, NO_PROJECT];
  const refusal = editor.refusalAt(String(argumentsIn(input).expected_revision));
  return refusal ? [true, refusal] : [false, new TextDecoder().decode(editor.json())];
}

function replace(save: Autosave, input: string, signal: AbortSignal) {
  const { project, expected_revision: expected } = argumentsIn(input);
  const next = WasmEditor.openJson(new TextEncoder().encode(String(project)));
  return save.replaceFromOutside(next, expected === undefined ? undefined : String(expected), signal);
}

function argumentsIn(input: string): Record<string, unknown> {
  return Object(JSON.parse(input));
}

function exactNumber(_key: string, value: unknown): unknown {
  const isLostInJson = typeof value === 'bigint' || (typeof value === 'number' && !Number.isFinite(value));
  return isLostInJson ? String(value) : value;
}
