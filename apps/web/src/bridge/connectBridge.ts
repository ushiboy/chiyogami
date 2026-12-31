import { messageOf } from '../messageOf';

const CODE_PATTERN = /^(\d{1,5})-([0-9a-f]+)$/;
const PORT_MAX = 0xffff;
const PROTOCOL = 'chiyogami.bridge.2';
const OTHER_VERSION =
  'the page cannot read this call; update the page and chiyogami-mcp to the same version and connect again';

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

interface Message {
  id: number;
  type?: unknown;
  name?: unknown;
  input?: unknown;
}

/**
 * Connects to the chiyogami-mcp of a connection code (`port-token`, from its `connect_browser` tool) and passes the
 * calls it forwards to `run` until the returned function is called. Throws a RangeError for a code that is not
 * of that form.
 */
export function connectBridge(code: string, run: RunTool, events: BridgeEvents): () => void {
  const socket = new WebSocket(addressOf(code), PROTOCOL);
  const running = new AbortController();
  const disconnect = () => {
    running.abort();
    socket.close();
  };
  socket.addEventListener('open', events.onOpen);
  socket.addEventListener('message', ({ data }) => {
    const message = messageIn(data);
    if (message) void answerTo(message, run, running.signal).then((answer) => socket.send(JSON.stringify(answer)));
    else disconnect();
  });
  socket.addEventListener('close', () => {
    running.abort();
    events.onClose();
  });
  return disconnect;
}

function addressOf(code: string): string {
  const [, port, token] = CODE_PATTERN.exec(code.trim()) ?? [];
  if (!port || !token || Number(port) > PORT_MAX)
    throw new RangeError('a connection code is a port, a hyphen and a token');
  return `ws://127.0.0.1:${port}/${token}`;
}

function messageIn(data: unknown): Message | undefined {
  try {
    const { id, ...fields }: Record<string, unknown> = Object(JSON.parse(String(data)));
    return typeof id === 'number' ? { ...fields, id } : undefined;
  } catch {
    return undefined;
  }
}

async function answerTo({ id, type, name, input }: Message, run: RunTool, signal: AbortSignal) {
  try {
    if (type !== 'call' || typeof name !== 'string' || typeof input !== 'string') throw new Error(OTHER_VERSION);
    return { type: 'done', id, value: await run(name, input, signal) };
  } catch (error) {
    return { type: 'failed', id, error: messageOf(error) };
  }
}
