// @vitest-environment jsdom
// @vitest-environment-options {"url":"http://localhost/"}
import { installWebMCP } from '@w3c/webmcp-polyfill';
import { beforeAll, describe, expect, it, vi } from 'vitest';

import { registerEditorTools } from './tools';

const PALETTE = [
  [0, 0, 0, 0],
  [0x33, 0x44, 0x55, 0xff],
];

function installPolyfill() {
  vi.stubGlobal('isSecureContext', true);
  installWebMCP();
}

function modelContext(): WebMCP.ModelContext {
  const context = document.modelContext;
  if (!context) throw new Error('the polyfill installs document.modelContext');
  return context;
}

async function renderCelTool(): Promise<WebMCP.Tool | undefined> {
  return (await modelContext().getTools()).find((tool) => tool.name === 'render_cel');
}

async function callRenderCel(input: object): Promise<string> {
  const tool = await renderCelTool();
  if (!tool) throw new Error('render_cel is registered');
  return modelContext().executeTool(tool, input);
}

describe('registerEditorTools', () => {
  beforeAll(() => {
    installPolyfill();
    return registerEditorTools(modelContext());
  });

  it('lets an agent find render_cel on the page', async () => {
    expect(await renderCelTool()).toBeDefined();
  });

  it('returns the RGBA the wasm core makes, as the MCP server does', async () => {
    expect(await callRenderCel({ pixels: [1, 0], palette: PALETTE })).toBe('[51,68,85,255,0,0,0,0]');
  });

  it('rejects an index outside the palette', async () => {
    await expect(callRenderCel({ pixels: [2], palette: PALETTE })).rejects.toThrow();
  });

  it('rejects a value that is not a byte instead of wrapping it', async () => {
    await expect(callRenderCel({ pixels: [257], palette: PALETTE })).rejects.toThrow();
  });
});

describe('unregistering', () => {
  it('removes render_cel from the page', async () => {
    installPolyfill();
    const unregister = registerEditorTools(modelContext());
    await expect.poll(renderCelTool).toBeDefined();

    unregister();

    await expect.poll(renderCelTool).toBeUndefined();
  });
});
