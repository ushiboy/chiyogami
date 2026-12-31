import { type FormEvent, useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { LuPlug } from 'react-icons/lu';

import { deploymentKey } from '../deploymentKey';
import { Dialog } from '../DialogButton';
import { Menu } from '../Menu';
import { messageOf } from '../messageOf';
import { connectBridge, type RunTool } from './connectBridge';

const NOT_CONNECTED = () => {};
const PERMISSION_NOTE = 'AI agents can read and edit this project while connected.';
const CONNECTED_NOTE = `Connected to chiyogami-mcp. ${PERMISSION_NOTE}`;
const NOT_OPENED =
  'Could not connect. Check that the connection code is the latest one, that chiyogami-mcp is running and of the same version as this page, and that the browser allows this page to connect to apps on this device.';

type Connection = { kind: 'disconnected'; problem?: string } | { kind: 'connecting' } | { kind: 'connected' };

interface Props {
  run: RunTool;
  onError?: (message: string) => void;
}

export function BridgeConnection({ run, onError }: Props) {
  const storedCodeKey = deploymentKey('chiyogami.bridgeCode');
  const [storedCode] = useState(() => sessionStorage.getItem(storedCodeKey));
  const [connection, setConnection] = useState<Connection>(
    storedCode ? { kind: 'connecting' } : { kind: 'disconnected' },
  );
  const [code, setCode] = useState('');
  const [isDialogOpen, setDialogOpen] = useState(false);
  const isDialogOpenRef = useRef(false);
  const connectionKindRef = useRef(connection.kind);
  const mcpButton = useRef<HTMLButtonElement>(null);
  const returnFocus = useRef(false);
  const onErrorRef = useRef(onError);
  const disconnectCurrent = useRef(NOT_CONNECTED);

  useLayoutEffect(() => {
    onErrorRef.current = onError;
    connectionKindRef.current = connection.kind;
  }, [connection.kind, onError]);

  useLayoutEffect(() => {
    isDialogOpenRef.current = isDialogOpen;
    if (!isDialogOpen && returnFocus.current) {
      returnFocus.current = false;
      if (mcpButton.current?.isConnected) mcpButton.current.focus();
    }
  }, [isDialogOpen]);

  const open = useCallback(
    (codeToUse: string) => {
      const disconnect = connectBridge(codeToUse, run, {
        onOpen: () => {
          if (disconnectCurrent.current !== disconnect) return;
          connectionKindRef.current = 'connected';
          setConnection({ kind: 'connected' });
          onErrorRef.current?.('');
          if (isDialogOpenRef.current) {
            returnFocus.current = true;
            setDialogOpen(false);
          }
        },
        onClose: () => {
          if (disconnectCurrent.current !== disconnect) return;
          disconnectCurrent.current = NOT_CONNECTED;
          sessionStorage.removeItem(storedCodeKey);
          const wasConnecting = connectionKindRef.current === 'connecting';
          connectionKindRef.current = 'disconnected';
          if (wasConnecting && isDialogOpenRef.current) {
            setConnection({ kind: 'disconnected', problem: NOT_OPENED });
          } else {
            setConnection({ kind: 'disconnected' });
            if (wasConnecting) onErrorRef.current?.(NOT_OPENED);
          }
        },
      });
      disconnectCurrent.current = disconnect;
      sessionStorage.setItem(storedCodeKey, codeToUse);
    },
    [storedCodeKey, run],
  );

  useEffect(() => {
    if (storedCode) open(storedCode);
    return () => {
      const disconnect = disconnectCurrent.current;
      disconnectCurrent.current = NOT_CONNECTED;
      disconnect();
    };
  }, [open, storedCode]);

  function openDialog() {
    onError?.('');
    setConnection((current) => (current.kind === 'disconnected' ? { kind: 'disconnected' } : current));
    setDialogOpen(true);
  }

  function closeDialog() {
    if (connection.kind === 'connecting') {
      const disconnect = disconnectCurrent.current;
      disconnectCurrent.current = NOT_CONNECTED;
      connectionKindRef.current = 'disconnected';
      sessionStorage.removeItem(storedCodeKey);
      setConnection({ kind: 'disconnected' });
      disconnect();
    }
    returnFocus.current = true;
    setDialogOpen(false);
  }

  function onSubmit(event: FormEvent) {
    event.preventDefault();
    try {
      open(code);
      connectionKindRef.current = 'connecting';
      setConnection({ kind: 'connecting' });
    } catch (error) {
      connectionKindRef.current = 'disconnected';
      setConnection({ kind: 'disconnected', problem: messageOf(error) });
    }
  }

  function stop() {
    const disconnect = disconnectCurrent.current;
    disconnectCurrent.current = NOT_CONNECTED;
    connectionKindRef.current = 'disconnected';
    sessionStorage.removeItem(storedCodeKey);
    onError?.('');
    setConnection({ kind: 'disconnected' });
    disconnect();
  }

  return (
    <>
      <Menu
        label="MCP"
        trigger="MCP"
        triggerRef={mcpButton}
        groups={[
          [{ label: 'Connect…', disabled: connection.kind === 'connected', onChoose: openDialog }],
          [{ label: 'Disconnect', disabled: connection.kind === 'disconnected', onChoose: stop }],
        ]}
      />
      {connection.kind === 'connected' && (
        <span
          className="ml-auto inline-flex shrink-0 items-center gap-1.5 text-small font-medium text-accent"
          title={CONNECTED_NOTE}
        >
          <LuPlug aria-hidden="true" className="size-4" />
          MCP Connected
        </span>
      )}
      {isDialogOpen && (
        <Dialog title="Connect to MCP" close={closeDialog}>
          <form onSubmit={onSubmit}>
            <h2>Connect to MCP</h2>
            <p>{PERMISSION_NOTE}</p>
            <label>
              Connection code
              <input autoFocus value={code} onChange={(event) => setCode(event.target.value)} />
            </label>
            {connection.kind === 'connecting' && <p role="status">Connecting…</p>}
            {connection.kind === 'disconnected' && connection.problem && <p role="alert">{connection.problem}</p>}
            <div className="dialog-actions">
              <button type="button" onClick={closeDialog}>
                Cancel
              </button>
              <button type="submit" disabled={connection.kind === 'connecting'}>
                Connect
              </button>
            </div>
          </form>
        </Dialog>
      )}
    </>
  );
}
