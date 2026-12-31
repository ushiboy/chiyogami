import { messageOf } from '../messageOf';

const CODE_PATTERN = /^(\d{1,5})-([0-9a-f]+)$/;
const PORT_MAX = 0xffff;

export interface BridgeEvents {
  onOpen: () => void;
  onClose: () => void;
}

export interface ToolResult {
  content: { type: string; text?: string; data?: string; mimeType?: string }[];
  isError: boolean;
}

/** Runs the tool `name` with the JSON text `input`, as the caller wrote it, unless its turn comes after `signal` is aborted. */
export type RunTool = (name: string, input: string, signal: AbortSignal) => Promise<ToolResult>;

interface Call {
  id: number;
  name: string;
  input: string;
}

/**
 * Connects to the chiyogami-mcp of a connection code (`port-token`, from its `connect_browser` tool) and passes the
 * calls it forwards to `run` until the returned function is called. Throws a RangeError for a code that is not
 * of that form.
 */
export function connectBridge(code: string, run: RunTool, events: BridgeEvents): () => void {
  const socket = new WebSocket(addressOf(code));
  const running = new AbortController();
  socket.addEventListener('open', events.onOpen);
  socket.addEventListener('message', ({ data }) => {
    const call = callIn(data);
    if (call) void answerTo(call, run, running.signal).then((answer) => socket.send(JSON.stringify(answer)));
  });
  socket.addEventListener('close', () => {
    running.abort();
    events.onClose();
  });
  return () => {
    running.abort();
    socket.close();
  };
}

function addressOf(code: string): string {
  const [, port, token] = CODE_PATTERN.exec(code.trim()) ?? [];
  if (!port || !token || Number(port) > PORT_MAX)
    throw new RangeError('a connection code is a port, a hyphen and a token');
  return `ws://127.0.0.1:${port}/${token}`;
}

function callIn(data: unknown): Call | undefined {
  if (typeof data !== 'string') return undefined;
  const { type, id, name, input } = fieldsOf(JSON.parse(data)) ?? {};
  if (type !== 'call' || typeof id !== 'number' || typeof name !== 'string' || typeof input !== 'string')
    return undefined;
  return { id, name, input };
}

function fieldsOf(value: unknown): Record<string, unknown> | undefined {
  return typeof value === 'object' && value !== null ? Object.fromEntries(Object.entries(value)) : undefined;
}

async function answerTo({ id, name, input }: Call, run: RunTool, signal: AbortSignal) {
  try {
    return { type: 'done', id, value: await run(name, input, signal) };
  } catch (error) {
    return { type: 'failed', id, error: messageOf(error) };
  }
}
