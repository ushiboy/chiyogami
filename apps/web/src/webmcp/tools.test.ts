// @vitest-environment jsdom
// @vitest-environment-options {"url":"http://localhost/"}
import { installWebMCP } from '@w3c/webmcp-polyfill';
import { beforeAll, describe, expect, it, vi } from 'vitest';

import { celToPng } from '../editor/core';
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

async function previewCelTool(): Promise<WebMCP.Tool | undefined> {
  return (await modelContext().getTools()).find((tool) => tool.name === 'preview_cel');
}

async function callPreviewCel(input: object): Promise<string> {
  const tool = await previewCelTool();
  if (!tool) throw new Error('preview_cel is registered');
  return modelContext().executeTool(tool, input);
}

describe('registerEditorTools', () => {
  beforeAll(() => {
    installPolyfill();
    return registerEditorTools(modelContext());
  });

  it('lets an agent find preview_cel on the page', async () => {
    expect(await previewCelTool()).toBeDefined();
  });

  it("returns the wasm core's PNG in the shape of MCP image content", async () => {
    const png = celToPng(2, new Uint8Array([1, 0, 0, 1]), new Uint8Array(PALETTE.flat()));

    expect(JSON.parse(await callPreviewCel({ width: 2, pixels: [1, 0, 0, 1], palette: PALETTE }))).toEqual({
      type: 'image',
      mimeType: 'image/png',
      data: png.toBase64(),
    });
  });

  it('rejects an index outside the palette', async () => {
    await expect(callPreviewCel({ width: 1, pixels: [2], palette: PALETTE })).rejects.toThrow();
  });

  it('rejects a value that is not a byte instead of wrapping it', async () => {
    await expect(callPreviewCel({ width: 1, pixels: [257], palette: PALETTE })).rejects.toThrow();
  });

  it.each([1.5, 2 ** 32 + 1, -(2 ** 32) + 1])('rejects a width of %d instead of wrapping it', async (width) => {
    await expect(callPreviewCel({ width, pixels: [1], palette: PALETTE })).rejects.toThrow();
  });

  it('rejects a palette entry that is not [r, g, b, a]', async () => {
    await expect(callPreviewCel({ width: 1, pixels: [0], palette: [[0, 0, 0]] })).rejects.toThrow();
  });
});

describe('unregistering', () => {
  it('removes preview_cel from the page', async () => {
    installPolyfill();
    const unregister = registerEditorTools(modelContext());
    await expect.poll(previewCelTool).toBeDefined();

    unregister();

    await expect.poll(previewCelTool).toBeUndefined();
  });
});
