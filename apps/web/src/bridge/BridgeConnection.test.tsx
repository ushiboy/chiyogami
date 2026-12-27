import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
// @vitest-environment jsdom
import { StrictMode } from 'react';
import { afterEach, describe, expect, it, vi } from 'vitest';

import { BridgeConnection } from './BridgeConnection';
import { type BridgeEvents, connectBridge } from './connectBridge';

vi.mock('./connectBridge', { spy: true });

const TOOLS: readonly WebMCP.ModelContextTool[] = [{ name: 'echo', description: 'Echo', execute: (input) => input }];
const CODE = '50123-f00d';
const STORED_CODE_KEY = 'chiyogami.bridgeCode:';

function connectedWith(code: string) {
  const disconnect = vi.fn();
  let events: BridgeEvents | undefined;
  vi.mocked(connectBridge).mockImplementationOnce((given, _tools, givenEvents) => {
    expect(given).toBe(code);
    events = givenEvents;
    return disconnect;
  });
  return {
    disconnect,
    open: () => act(() => events?.onOpen()),
    close: () => act(() => events?.onClose()),
  };
}

function pasteAndConnect(code: string) {
  fireEvent.change(screen.getByRole('textbox', { name: 'Connection code' }), { target: { value: code } });
  fireEvent.click(screen.getByRole('button', { name: 'Connect' }));
}

afterEach(() => {
  cleanup();
  sessionStorage.clear();
  vi.unstubAllEnvs();
  vi.mocked(connectBridge).mockClear();
});

describe('BridgeConnection', () => {
  it('connects with a pasted code, lends the editor tools and says when it is connected', () => {
    const bridge = connectedWith(CODE);
    render(<BridgeConnection tools={TOOLS} />);

    pasteAndConnect(CODE);
    bridge.open();

    expect(connectBridge).toHaveBeenCalledWith(CODE, TOOLS, expect.anything());
    expect(screen.getByText(/^Connected to chiyogami-mcp/)).toBeDefined();
  });

  it('connects again with the same code after the page reloads', () => {
    const bridge = connectedWith(CODE);
    sessionStorage.setItem(STORED_CODE_KEY, CODE);

    render(<BridgeConnection tools={TOOLS} />);
    bridge.open();

    expect(screen.getByText(/^Connected to chiyogami-mcp/)).toBeDefined();
  });

  it('disconnects on request and forgets the code, even if the page reloads before the connection has closed', () => {
    const bridge = connectedWith(CODE);
    const { unmount } = render(<BridgeConnection tools={TOOLS} />);
    pasteAndConnect(CODE);
    bridge.open();

    fireEvent.click(screen.getByRole('button', { name: 'Disconnect' }));
    expect(bridge.disconnect).toHaveBeenCalled();
    unmount();
    bridge.close();
    render(<BridgeConnection tools={TOOLS} />);

    expect(screen.getByRole('button', { name: 'Connect' })).toBeDefined();
    expect(connectBridge).toHaveBeenCalledOnce();
  });

  it('shows that chiyogami-mcp went away and forgets its code', () => {
    const bridge = connectedWith(CODE);
    render(<BridgeConnection tools={TOOLS} />);
    pasteAndConnect(CODE);
    bridge.open();

    bridge.close();

    expect(screen.getByRole('button', { name: 'Connect' })).toBeDefined();
    expect(sessionStorage.getItem(STORED_CODE_KEY)).toBeNull();
  });

  it('keeps the code when the page itself goes away, so a reload connects again', () => {
    const bridge = connectedWith(CODE);
    const { unmount } = render(<BridgeConnection tools={TOOLS} />);
    pasteAndConnect(CODE);
    bridge.open();

    unmount();
    bridge.close();

    expect(bridge.disconnect).toHaveBeenCalled();
    expect(sessionStorage.getItem(STORED_CODE_KEY)).toBe(CODE);
  });

  it('REQ-026 and REQ-028 connects again only in the deployment the code was pasted into', () => {
    vi.stubEnv('BASE_URL', '/one/');
    connectedWith(CODE);
    const one = render(<BridgeConnection tools={TOOLS} />);
    pasteAndConnect(CODE);
    one.unmount();

    vi.stubEnv('BASE_URL', '/two/');
    const two = render(<BridgeConnection tools={TOOLS} />);
    expect(screen.getByRole('button', { name: 'Connect' })).toBeDefined();
    expect(connectBridge).toHaveBeenCalledOnce();
    two.unmount();

    vi.stubEnv('BASE_URL', '/one/');
    connectedWith(CODE);
    render(<BridgeConnection tools={TOOLS} />);
    expect(connectBridge).toHaveBeenCalledTimes(2);
  });

  it('ignores a connection it already replaced when that one closes late, as after StrictMode or a hot update', () => {
    sessionStorage.setItem(STORED_CODE_KEY, CODE);
    const replaced = connectedWith(CODE);
    const current = connectedWith(CODE);

    render(
      <StrictMode>
        <BridgeConnection tools={TOOLS} />
      </StrictMode>,
    );
    current.open();
    replaced.close();

    expect(replaced.disconnect).toHaveBeenCalled();
    expect(screen.getByText(/^Connected to chiyogami-mcp/)).toBeDefined();
    expect(sessionStorage.getItem(STORED_CODE_KEY)).toBe(CODE);
  });

  it('REQ-013 says while connected that agents can read but not edit the project', () => {
    const bridge = connectedWith(CODE);
    render(<BridgeConnection tools={TOOLS} />);
    pasteAndConnect(CODE);
    expect(screen.queryByText(/read/)).toBeNull();
    bridge.open();

    expect(screen.getByText(/read this project, not edit it/)).toBeDefined();
    fireEvent.click(screen.getByRole('button', { name: 'Disconnect' }));
    expect(screen.queryByText(/read this project/)).toBeNull();
  });

  it.each(['pasted', 'stored'])('REQ-028 says what to check when a %s code does not connect', (origin) => {
    const bridge = connectedWith(CODE);
    if (origin === 'stored') sessionStorage.setItem(STORED_CODE_KEY, CODE);
    render(<BridgeConnection tools={TOOLS} />);
    if (origin === 'pasted') pasteAndConnect(CODE);
    expect(screen.queryByRole('alert')).toBeNull();

    bridge.close();

    const reason = screen.getByRole('alert').textContent;
    for (const check of [/connection code/, /chiyogami-mcp is running/, /browser allows/])
      expect(reason).toMatch(check);
    expect(sessionStorage.getItem(STORED_CODE_KEY)).toBeNull();
  });

  it('REQ-028 clears the reason when the code is tried again and connects', () => {
    const refused = connectedWith(CODE);
    render(<BridgeConnection tools={TOOLS} />);
    pasteAndConnect(CODE);
    refused.close();
    const allowed = connectedWith(CODE);

    fireEvent.click(screen.getByRole('button', { name: 'Connect' }));
    expect(screen.queryByRole('alert')).toBeNull();
    allowed.open();

    expect(screen.getByText(/^Connected to chiyogami-mcp/)).toBeDefined();
  });

  it.each(['waiting', 'connected'])('REQ-028 shows no reason after the user stops a %s connection', (state) => {
    const bridge = connectedWith(CODE);
    render(<BridgeConnection tools={TOOLS} />);
    pasteAndConnect(CODE);
    if (state === 'connected') bridge.open();

    fireEvent.click(screen.getByRole('button', { name: 'Disconnect' }));
    bridge.close();

    expect(screen.getByRole('button', { name: 'Connect' })).toBeDefined();
    expect(screen.queryByRole('alert')).toBeNull();
  });

  it('says what is wrong with a code that is not a connection code', () => {
    vi.mocked(connectBridge).mockImplementationOnce(() => {
      throw new RangeError('a connection code is a port, a hyphen and a token');
    });
    render(<BridgeConnection tools={TOOLS} />);

    pasteAndConnect('hello');

    expect(screen.getByRole('alert').textContent).toMatch(/port, a hyphen and a token/);
    expect(sessionStorage.getItem(STORED_CODE_KEY)).toBeNull();
  });
});
