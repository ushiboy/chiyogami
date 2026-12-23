const CODE_PATTERN = /^(\d{1,5})-([0-9a-f]+)$/;
const PORT_MAX = 0xffff;

export interface BridgeEvents {
  onOpen: () => void;
  onClose: () => void;
}

interface Call {
  id: number;
  name: string;
  input: Record<string, unknown>;
}

/**
 * Connects to the chiyogami-mcp of a connection code (`port-token`, from its `connect_browser` tool) and runs the
 * calls it forwards with `tools` until the returned function is called. Throws a RangeError for a code that is not
 * of that form.
 */
export function connectBridge(
  code: string,
  tools: readonly WebMCP.ModelContextTool[],
  events: BridgeEvents,
): () => void {
  const socket = new WebSocket(addressOf(code));
  const running = new AbortController();
  socket.addEventListener('open', events.onOpen);
  socket.addEventListener('message', ({ data }) => {
    const call = callIn(data);
    if (call) void run(call, tools, running.signal).then((answer) => socket.send(JSON.stringify(answer)));
  });
  socket.addEventListener('close', () => {
    running.abort();
    events.onClose();
  });
  return () => socket.close();
}

export function messageOf(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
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
  const inputFields = fieldsOf(input);
  if (type !== 'call' || typeof id !== 'number' || typeof name !== 'string' || !inputFields) return undefined;
  return { id, name, input: inputFields };
}

function fieldsOf(value: unknown): Record<string, unknown> | undefined {
  return typeof value === 'object' && value !== null ? Object.fromEntries(Object.entries(value)) : undefined;
}

async function run({ id, name, input }: Call, tools: readonly WebMCP.ModelContextTool[], signal: AbortSignal) {
  const tool = tools.find((candidate) => candidate.name === name);
  if (!tool) return { type: 'failed', id, error: `no tool named ${name}` };
  try {
    return { type: 'done', id, value: await tool.execute(input, { signal }) };
  } catch (error) {
    return { type: 'failed', id, error: messageOf(error) };
  }
}
