import { once } from 'node:events';
import type { AddressInfo } from 'node:net';

import { afterEach, describe, expect, it, vi } from 'vitest';
import { type WebSocket, WebSocketServer } from 'ws';

import { connectBridge } from './connectBridge';

const FAKE_TOKEN = 'f00d';

const IMAGE = { type: 'image', mimeType: 'image/png', data: 'iVBORw0KGgo=' };

const TOOLS: readonly WebMCP.ModelContextTool[] = [
  {
    name: 'preview_image',
    description: 'Give an image and the input',
    inputSchema: { type: 'object' },
    execute: (input) => ({ content: [IMAGE, { type: 'text', text: JSON.stringify(input) }], isError: false }),
  },
  {
    name: 'refuse',
    description: 'Always fail',
    execute: () => {
      throw new RangeError('no such cel');
    },
  },
];

const servers: WebSocketServer[] = [];
const disconnects: (() => void)[] = [];

async function startFakeServer() {
  const server = new WebSocketServer({ host: '127.0.0.1', port: 0 });
  servers.push(server);
  await once(server, 'listening');
  const { port } = server.address() as AddressInfo;
  const page = once(server, 'connection').then(([socket, request]) => ({ socket, path: request.url }));
  return { code: `${port}-${FAKE_TOKEN}`, page };
}

async function nextMessage(socket: WebSocket): Promise<unknown> {
  const [data] = await once(socket, 'message');
  return JSON.parse(String(data));
}

function connect(code: string, events = { onOpen: vi.fn(), onClose: vi.fn() }) {
  disconnects.push(connectBridge(code, TOOLS, events));
  return events;
}

afterEach(() => {
  disconnects.splice(0).forEach((disconnect) => disconnect());
  servers.splice(0).forEach((server) => server.close());
});

describe('connectBridge', () => {
  it('connects to the port of the code with its token', async () => {
    const server = await startFakeServer();
    const events = connect(server.code);

    const { path } = await server.page;

    expect(path).toBe(`/${FAKE_TOKEN}`);
    await expect.poll(() => events.onOpen).toHaveBeenCalled();
  });

  it('runs a called tool and sends back what it returns', async () => {
    const server = await startFakeServer();
    connect(server.code);
    const { socket } = await server.page;

    socket.send(JSON.stringify({ type: 'call', id: 7, name: 'preview_image', input: { width: 1 } }));

    const value = { content: [IMAGE, { type: 'text', text: '{"width":1}' }], isError: false };
    expect(await nextMessage(socket)).toEqual({ type: 'done', id: 7, value });
  });

  it('sends back why a called tool failed', async () => {
    const server = await startFakeServer();
    connect(server.code);
    const { socket } = await server.page;

    socket.send(JSON.stringify({ type: 'call', id: 8, name: 'refuse', input: {} }));

    expect(await nextMessage(socket)).toEqual({ type: 'failed', id: 8, error: 'no such cel' });
  });

  it('refuses a call to a tool the page did not lend', async () => {
    const server = await startFakeServer();
    connect(server.code);
    const { socket } = await server.page;

    socket.send(JSON.stringify({ type: 'call', id: 9, name: 'format_disk', input: {} }));

    expect(await nextMessage(socket)).toEqual({ type: 'failed', id: 9, error: 'no tool named format_disk' });
  });

  it('tells the caller when the server goes away', async () => {
    const server = await startFakeServer();
    const events = connect(server.code);
    const { socket } = await server.page;

    socket.close();

    await expect.poll(() => events.onClose).toHaveBeenCalled();
  });

  it('closes the connection when disconnected', async () => {
    const server = await startFakeServer();
    const disconnect = connectBridge(server.code, TOOLS, { onOpen: vi.fn(), onClose: vi.fn() });
    const { socket } = await server.page;

    disconnect();

    await once(socket, 'close');
  });

  it.each(['', '5173', 'localhost:5173-f00d', '70000-f00d', '5173-'])('refuses %j as a connection code', (code) => {
    expect(() => connectBridge(code, TOOLS, { onOpen: vi.fn(), onClose: vi.fn() })).toThrow(RangeError);
  });
});
