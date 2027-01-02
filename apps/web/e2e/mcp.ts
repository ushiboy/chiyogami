import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { createInterface } from 'node:readline';
import { fileURLToPath } from 'node:url';

const SERVER = fileURLToPath(new URL('../../../target/debug/chiyogami-mcp', import.meta.url));
const TOKEN = 'a-token-only-for-e2e';
const READY = /^chiyogami-mcp is ready at (http:\/\/127\.0\.0\.1:\d+\/mcp)$/;
const PROTOCOL_VERSION = '2025-06-18';

interface Result {
  protocolVersion?: string;
  isError: boolean;
  content: { text: string }[];
}

interface Response {
  id: number;
  result?: Result;
  error?: object;
}

type Send = (message: object) => unknown;
type Request = (id: number, method: string, params: object) => Promise<Response>;
export type McpClient = Awaited<ReturnType<typeof initialize>>;

/** Starts chiyogami-mcp with `args` as an AI client does, and calls its tools over stdio. */
export async function startMcp(...args: string[]) {
  const server = spawn(SERVER, args, { stdio: ['pipe', 'pipe', 'inherit'] });
  await once(server, 'spawn');
  const waiting = new Map<number, (response: Response) => void>();
  createInterface(server.stdout).on('line', (line) => {
    const response: Response = JSON.parse(line);
    waiting.get(response.id)?.(response);
    waiting.delete(response.id);
  });
  const send = (message: object) => server.stdin.write(`${JSON.stringify({ jsonrpc: '2.0', ...message })}\n`);
  function request(id: number, method: string, params: object) {
    send({ id, method, params });
    return new Promise<Response>((resolve) => waiting.set(id, resolve));
  }
  return { ...(await initialize(send, request)), stop: () => server.kill() };
}

/** Starts chiyogami-mcp as the resident server, to which one AI client after another connects over HTTP. */
export async function startResidentMcp() {
  const server = spawn(SERVER, ['--http', '0'], {
    stdio: ['ignore', 'pipe', 'inherit'],
    env: { ...process.env, CHIYOGAMI_MCP_TOKEN: TOKEN },
  });
  const url = await new Promise<string>((resolve, reject) => {
    server.once('error', reject);
    server.once('exit', (code, signal) =>
      reject(new Error(`chiyogami-mcp ended before it was ready: ${code ?? signal}`)),
    );
    createInterface(server.stdout).once('line', (line) => {
      const ready = READY.exec(line)?.[1];
      if (ready) return resolve(ready);
      server.kill();
      reject(new Error(`chiyogami-mcp is not ready: ${line}`));
    });
  });
  async function send(message: object) {
    const response = await fetch(url, {
      method: 'POST',
      headers: {
        authorization: `Bearer ${TOKEN}`,
        'content-type': 'application/json',
        accept: 'application/json, text/event-stream',
      },
      body: JSON.stringify({ jsonrpc: '2.0', ...message }),
    });
    if (!response.ok) throw new Error(`chiyogami-mcp answered ${response.status}: ${await response.text()}`);
    return response;
  }
  const request = async (id: number, method: string, params: object): Promise<Response> =>
    (await send({ id, method, params })).json();
  return { connect: () => initialize(send, request), stop: () => server.kill() };
}

async function initialize(send: Send, request: Request) {
  let lastId = 0;
  async function requestNext(method: string, params: object) {
    const { result, error } = await request((lastId += 1), method, params);
    if (!result) throw new Error(`${method} failed: ${JSON.stringify(error)}`);
    return result;
  }
  const { protocolVersion } = await requestNext('initialize', {
    protocolVersion: PROTOCOL_VERSION,
    capabilities: {},
    clientInfo: { name: 'e2e', version: '1' },
  });
  if (protocolVersion !== PROTOCOL_VERSION) throw new Error(`initialize answered the version ${protocolVersion}`);
  await send({ method: 'notifications/initialized' });
  return {
    async call(name: string, input: object = {}) {
      const { content, isError } = await requestNext('tools/call', { name, arguments: input });
      return { isError, text: content.at(-1)?.text ?? '' };
    },
  };
}
