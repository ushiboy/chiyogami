import { once } from 'node:events';
import type { AddressInfo } from 'node:net';

import { afterEach, describe, expect, it, vi } from 'vitest';
import { type WebSocket, WebSocketServer } from 'ws';

import { connectBridge, type RunTool } from './connectBridge';

const FAKE_TOKEN = 'f00d';

const IMAGE = { type: 'image', mimeType: 'image/png', data: 'iVBORw0KGgo=' };

const run = vi.fn<RunTool>(async (name, input) => {
  if (name === 'refuse') throw new RangeError('no such cel');
  return { content: [IMAGE, { type: 'text', text: input }], isError: false };
});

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
  disconnects.push(connectBridge(code, run, events));
  return events;
}

afterEach(() => {
  disconnects.splice(0).forEach((disconnect) => disconnect());
  servers.splice(0).forEach((server) => server.close());
});

describe('connectBridge', () => {
  it('connects to the port of the code with its token and the version of its messages', async () => {
    const server = await startFakeServer();
    const events = connect(server.code);

    const { path, socket } = await server.page;

    expect(socket.protocol).toBe('chiyogami.bridge.2');
    expect(path).toBe(`/${FAKE_TOKEN}`);
    await expect.poll(() => events.onOpen).toHaveBeenCalled();
  });

  it('REQ-014 runs a called tool with its arguments as they were written and sends back what it returns', async () => {
    const server = await startFakeServer();
    connect(server.code);
    const { socket } = await server.page;

    socket.send(JSON.stringify({ type: 'call', id: 7, name: 'set_pixels', input: '{"x":2.0}' }));

    const value = { content: [IMAGE, { type: 'text', text: '{"x":2.0}' }], isError: false };
    expect(await nextMessage(socket)).toEqual({ type: 'done', id: 7, value });
  });

  it('sends back why a called tool failed', async () => {
    const server = await startFakeServer();
    connect(server.code);
    const { socket } = await server.page;

    socket.send(JSON.stringify({ type: 'call', id: 8, name: 'refuse', input: '{}' }));

    expect(await nextMessage(socket)).toEqual({ type: 'failed', id: 8, error: 'no such cel' });
  });

  it('REQ-028 answers at once that a call of another version cannot be run', async () => {
    const server = await startFakeServer();
    connect(server.code);
    const { socket } = await server.page;

    for (const message of [
      { type: 'call', name: 'set_pixels', input: { x: 2 } },
      { type: 'call', name: 7, input: '{}' },
      { type: 'cancel' },
    ]) {
      socket.send(JSON.stringify({ ...message, id: 10 }));
      const error = expect.stringMatching(/same version/);
      expect(await nextMessage(socket)).toEqual({ type: 'failed', id: 10, error });
    }
  });

  it.each(['{', '7', 'null', '{"type":"call","name":"undo","input":"{}"}'])(
    'REQ-028 disconnects from a server that sends %s, which it cannot answer',
    async (message) => {
      const server = await startFakeServer();
      const events = connect(server.code);
      const { socket } = await server.page;

      socket.send(message);

      await once(socket, 'close');
      await expect.poll(() => events.onClose).toHaveBeenCalled();
    },
  );

  it('tells the caller when the server goes away', async () => {
    const server = await startFakeServer();
    const events = connect(server.code);
    const { socket } = await server.page;

    socket.close();

    await expect.poll(() => events.onClose).toHaveBeenCalled();
  });

  it('closes the connection when disconnected', async () => {
    const server = await startFakeServer();
    const disconnect = connectBridge(server.code, run, { onOpen: vi.fn(), onClose: vi.fn() });
    const { socket } = await server.page;

    disconnect();

    await once(socket, 'close');
  });

  it.each(['the page', 'the server'])('REQ-028 gives up the calls that still wait when %s disconnects', async (who) => {
    const server = await startFakeServer();
    const disconnect = connectBridge(server.code, run, { onOpen: vi.fn(), onClose: vi.fn() });
    const { socket } = await server.page;
    const { promise: called, resolve } = Promise.withResolvers<AbortSignal>();
    run.mockImplementationOnce((_name, _input, signal) => {
      resolve(signal);
      return new Promise(() => {});
    });
    socket.send(JSON.stringify({ type: 'call', id: 9, name: 'rename_image', input: '{}' }));
    const signal = await called;
    expect(signal.aborted).toBe(false);

    if (who === 'the page') {
      disconnect();
      expect(signal.aborted).toBe(true);
    } else {
      socket.close();
      await expect.poll(() => signal.aborted).toBe(true);
    }
  });

  it.each(['', '5173', 'localhost:5173-f00d', '70000-f00d', '5173-'])('refuses %j as a connection code', (code) => {
    expect(() => connectBridge(code, run, { onOpen: vi.fn(), onClose: vi.fn() })).toThrow(RangeError);
  });
});
