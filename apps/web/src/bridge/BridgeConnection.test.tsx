import { act, cleanup, fireEvent, render, screen, within } from '@testing-library/react';
// @vitest-environment jsdom
import { StrictMode } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { BridgeConnection } from './BridgeConnection';
import { type BridgeEvents, connectBridge, type RunTool } from './connectBridge';

vi.mock('./connectBridge', { spy: true });

const runTool: RunTool = async (_name, text) => ({ content: [{ type: 'text', text }], isError: false });
const CODE = '50123-f00d';
const STORED_CODE_KEY = 'chiyogami.bridgeCode:';

function connectedWith(code: string) {
  const disconnect = vi.fn();
  let events: BridgeEvents | undefined;
  vi.mocked(connectBridge).mockImplementationOnce((given, _run, givenEvents) => {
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

function menuItem(name: string) {
  const item = [...document.querySelectorAll<HTMLButtonElement>('[role="menuitem"]')].find(
    ({ textContent }) => textContent === name,
  );
  if (!item) throw new Error(`No menu item ${name}`);
  return item;
}

function openConnectDialog() {
  fireEvent.click(menuItem('Connect…'));
  return within(screen.getByRole('dialog', { name: 'Connect to MCP' }));
}

function pasteAndConnect(code: string) {
  const dialog = screen.queryByRole('dialog', { name: 'Connect to MCP' })
    ? within(screen.getByRole('dialog', { name: 'Connect to MCP' }))
    : openConnectDialog();
  fireEvent.change(dialog.getByRole('textbox', { name: 'Connection code' }), { target: { value: code } });
  fireEvent.click(dialog.getByRole('button', { name: 'Connect' }));
}

beforeEach(() => {
  Object.assign(HTMLDialogElement.prototype, {
    showModal(this: HTMLDialogElement) {
      this.open = true;
    },
    close(this: HTMLDialogElement) {
      this.open = false;
    },
  });
  HTMLElement.prototype.hidePopover = () => {};
});

afterEach(() => {
  cleanup();
  sessionStorage.clear();
  vi.unstubAllEnvs();
  vi.mocked(connectBridge).mockClear();
});

describe('BridgeConnection', () => {
  it('shows MCP menu with Connect… and Disconnect separated, disabled states, and connects via dialog', () => {
    const bridge = connectedWith(CODE);
    render(<BridgeConnection run={runTool} />);

    const trigger = screen.getByRole('button', { name: 'MCP' });
    expect(trigger.getAttribute('aria-haspopup')).toBe('menu');
    expect(
      [...document.querySelectorAll('[role="menu"] [role="group"]')].map((group) =>
        [...group.querySelectorAll('[role="menuitem"]')].map(({ textContent }) => textContent),
      ),
    ).toEqual([['Connect…'], ['Disconnect']]);
    expect(menuItem('Connect…').disabled).toBe(false);
    expect(menuItem('Disconnect').disabled).toBe(true);
    expect(screen.queryByText('MCP Connected')).toBeNull();

    const dialog = openConnectDialog();
    expect(dialog.getByText(/read and edit this project while connected/)).toBeDefined();
    pasteAndConnect(CODE);
    expect(dialog.getByText('Connecting…')).toBeDefined();
    bridge.open();

    expect(connectBridge).toHaveBeenCalledWith(CODE, runTool, expect.anything());
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(document.activeElement).toBe(trigger);
    expect(menuItem('Connect…').disabled).toBe(true);
    expect(menuItem('Disconnect').disabled).toBe(false);
    const indicator = screen.getByText('MCP Connected');
    expect(indicator.title).toMatch(/read and edit this project while connected/);
  });

  it('connects again with the same code after the page reloads', () => {
    const bridge = connectedWith(CODE);
    sessionStorage.setItem(STORED_CODE_KEY, CODE);

    render(<BridgeConnection run={runTool} />);
    bridge.open();

    expect(screen.getByText('MCP Connected')).toBeDefined();
  });

  it('disconnects on request and forgets the code, even if the page reloads before the connection has closed', () => {
    const bridge = connectedWith(CODE);
    const { unmount } = render(<BridgeConnection run={runTool} />);
    pasteAndConnect(CODE);
    bridge.open();

    fireEvent.click(menuItem('Disconnect'));
    expect(bridge.disconnect).toHaveBeenCalled();
    unmount();
    bridge.close();
    render(<BridgeConnection run={runTool} />);

    expect(menuItem('Connect…').disabled).toBe(false);
    expect(menuItem('Disconnect').disabled).toBe(true);
    expect(connectBridge).toHaveBeenCalledOnce();
  });

  it('shows that chiyogami-mcp went away and forgets its code', () => {
    const bridge = connectedWith(CODE);
    render(<BridgeConnection run={runTool} />);
    pasteAndConnect(CODE);
    bridge.open();

    bridge.close();

    expect(screen.queryByText('MCP Connected')).toBeNull();
    expect(menuItem('Connect…').disabled).toBe(false);
    expect(menuItem('Disconnect').disabled).toBe(true);
    expect(sessionStorage.getItem(STORED_CODE_KEY)).toBeNull();
  });

  it('keeps the code when the page itself goes away, so a reload connects again', () => {
    const bridge = connectedWith(CODE);
    const { unmount } = render(<BridgeConnection run={runTool} />);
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
    const one = render(<BridgeConnection run={runTool} />);
    pasteAndConnect(CODE);
    one.unmount();

    vi.stubEnv('BASE_URL', '/two/');
    const two = render(<BridgeConnection run={runTool} />);
    expect(menuItem('Connect…').disabled).toBe(false);
    expect(connectBridge).toHaveBeenCalledOnce();
    two.unmount();

    vi.stubEnv('BASE_URL', '/one/');
    connectedWith(CODE);
    render(<BridgeConnection run={runTool} />);
    expect(connectBridge).toHaveBeenCalledTimes(2);
  });

  it('ignores a connection it already replaced when that one closes late, as after StrictMode or a hot update', () => {
    sessionStorage.setItem(STORED_CODE_KEY, CODE);
    const replaced = connectedWith(CODE);
    const current = connectedWith(CODE);

    render(
      <StrictMode>
        <BridgeConnection run={runTool} />
      </StrictMode>,
    );
    current.open();
    replaced.close();

    expect(replaced.disconnect).toHaveBeenCalled();
    expect(screen.getByText('MCP Connected')).toBeDefined();
    expect(sessionStorage.getItem(STORED_CODE_KEY)).toBe(CODE);
  });

  it('REQ-014 explains that agents can edit in both the Connect dialog and the connected indicator tooltip', () => {
    const bridge = connectedWith(CODE);
    render(<BridgeConnection run={runTool} />);
    pasteAndConnect(CODE);
    expect(screen.queryByText('MCP Connected')).toBeNull();
    bridge.open();

    expect(screen.getByText('MCP Connected').title).toMatch(/read and edit this project while connected/);
    fireEvent.click(menuItem('Disconnect'));
    expect(screen.queryByText('MCP Connected')).toBeNull();
  });

  it('REQ-028 shows failure in the dialog and keeps the pasted code for retry', () => {
    const bridge = connectedWith(CODE);
    render(<BridgeConnection run={runTool} />);
    pasteAndConnect(CODE);
    expect(screen.queryByRole('alert')).toBeNull();

    bridge.close();

    const dialog = within(screen.getByRole('dialog', { name: 'Connect to MCP' }));
    const reason = dialog.getByRole('alert').textContent;
    for (const check of [/connection code/, /chiyogami-mcp is running/, /same version/, /browser allows/])
      expect(reason).toMatch(check);
    expect(dialog.getByRole<HTMLInputElement>('textbox', { name: 'Connection code' }).value).toBe(CODE);
    expect(sessionStorage.getItem(STORED_CODE_KEY)).toBeNull();
  });

  it('REQ-028 reports stored reload reconnect failure through onError when the dialog is closed', () => {
    const bridge = connectedWith(CODE);
    const onError = vi.fn();
    sessionStorage.setItem(STORED_CODE_KEY, CODE);
    render(<BridgeConnection run={runTool} onError={onError} />);

    bridge.close();

    expect(onError).toHaveBeenCalledWith(expect.stringMatching(/connection code/));
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(sessionStorage.getItem(STORED_CODE_KEY)).toBeNull();
  });

  it('REQ-028 clears the reason when the code is tried again and connects', () => {
    const refused = connectedWith(CODE);
    render(<BridgeConnection run={runTool} />);
    pasteAndConnect(CODE);
    refused.close();
    const allowed = connectedWith(CODE);

    fireEvent.click(within(screen.getByRole('dialog')).getByRole('button', { name: 'Connect' }));
    expect(screen.queryByRole('alert')).toBeNull();
    allowed.open();

    expect(screen.getByText('MCP Connected')).toBeDefined();
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it.each(['Cancel', 'Escape'])('REQ-028 aborts a pending connection when closing the dialog via %s', (way) => {
    const bridge = connectedWith(CODE);
    const onError = vi.fn();
    render(<BridgeConnection run={runTool} onError={onError} />);
    pasteAndConnect(CODE);

    if (way === 'Cancel') fireEvent.click(within(screen.getByRole('dialog')).getByRole('button', { name: 'Cancel' }));
    else fireEvent(screen.getByRole('dialog'), new Event('cancel', { cancelable: true }));

    expect(bridge.disconnect).toHaveBeenCalled();
    expect(sessionStorage.getItem(STORED_CODE_KEY)).toBeNull();
    bridge.open();
    bridge.close();
    expect(screen.queryByText('MCP Connected')).toBeNull();
    expect(onError).not.toHaveBeenCalledWith(expect.stringMatching(/Could not connect/));
    expect(openConnectDialog().getByRole<HTMLInputElement>('textbox', { name: 'Connection code' }).value).toBe(CODE);
  });

  it('REQ-028 shows no reason after the user stops a connected connection', () => {
    const bridge = connectedWith(CODE);
    const onError = vi.fn();
    render(<BridgeConnection run={runTool} onError={onError} />);
    pasteAndConnect(CODE);
    bridge.open();

    fireEvent.click(menuItem('Disconnect'));
    bridge.close();

    expect(menuItem('Connect…').disabled).toBe(false);
    expect(screen.queryByRole('alert')).toBeNull();
    expect(onError).not.toHaveBeenCalledWith(expect.stringMatching(/Could not connect/));
  });

  it('says what is wrong with a code that is not a connection code', () => {
    vi.mocked(connectBridge).mockImplementationOnce(() => {
      throw new RangeError('a connection code is a port, a hyphen and a token');
    });
    render(<BridgeConnection run={runTool} />);

    pasteAndConnect('hello');

    expect(within(screen.getByRole('dialog')).getByRole('alert').textContent).toMatch(/port, a hyphen and a token/);
    expect(sessionStorage.getItem(STORED_CODE_KEY)).toBeNull();
  });
});
