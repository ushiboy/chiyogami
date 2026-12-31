import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { fileURLToPath } from 'node:url';

const SERVER = fileURLToPath(new URL('../../../target/debug/chiyogami-mcp', import.meta.url));

interface ToolResult {
  isError: boolean;
  content: { text: string }[];
}

/** Starts chiyogami-mcp with `args` as an AI client does, and calls its tools over stdio. */
export async function startMcp(...args: string[]) {
  const server = spawn(SERVER, args, { stdio: ['pipe', 'pipe', 'inherit'] });
  await once(server, 'spawn');
  const waiting = new Map<number, (result: ToolResult) => void>();
  let lastId = 0;
  let unread = '';
  server.stdout.setEncoding('utf8').on('data', (text: string) => {
    const lines = (unread + text).split('\n');
    unread = lines.pop() ?? '';
    for (const line of lines) {
      const { id, result, error } = JSON.parse(line);
      waiting.get(id)?.(error ?? result);
      waiting.delete(id);
    }
  });
  const send = (message: object) => server.stdin.write(`${JSON.stringify({ jsonrpc: '2.0', ...message })}\n`);
  function request(method: string, params: object) {
    lastId += 1;
    send({ id: lastId, method, params });
    return new Promise<ToolResult>((resolve) => waiting.set(lastId, resolve));
  }
  await request('initialize', {
    protocolVersion: '2025-06-18',
    capabilities: {},
    clientInfo: { name: 'e2e', version: '1' },
  });
  send({ method: 'notifications/initialized' });
  return {
    async call(name: string, input: object = {}) {
      const { content, isError } = await request('tools/call', { name, arguments: input });
      return { isError, text: content.at(-1)?.text ?? '' };
    },
    stop: () => server.kill(),
  };
}
