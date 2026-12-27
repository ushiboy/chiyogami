import { type FormEvent, useCallback, useEffect, useRef, useState } from 'react';

import { deploymentKey } from '../deploymentKey';
import { messageOf } from '../messageOf';
import { connectBridge } from './connectBridge';

const NOT_CONNECTED = () => {};
const NOT_OPENED =
  'Could not connect. Check that the connection code is the latest one, that chiyogami-mcp is running, and that the browser allows this page to connect to apps on this device.';

type Connection = { kind: 'disconnected'; problem?: string } | { kind: 'connecting' } | { kind: 'connected' };

interface Props {
  tools: readonly WebMCP.ModelContextTool[];
}

export function BridgeConnection({ tools }: Props) {
  const storedCodeKey = deploymentKey('chiyogami.bridgeCode');
  const [storedCode] = useState(() => sessionStorage.getItem(storedCodeKey));
  const [connection, setConnection] = useState<Connection>(
    storedCode ? { kind: 'connecting' } : { kind: 'disconnected' },
  );
  const [code, setCode] = useState('');
  const disconnectCurrent = useRef(NOT_CONNECTED);

  const open = useCallback(
    (codeToUse: string) => {
      const disconnect = connectBridge(codeToUse, tools, {
        onOpen: () => {
          if (disconnectCurrent.current === disconnect) setConnection({ kind: 'connected' });
        },
        onClose: () => {
          if (disconnectCurrent.current !== disconnect) return;
          disconnectCurrent.current = NOT_CONNECTED;
          sessionStorage.removeItem(storedCodeKey);
          setConnection(({ kind }) => ({
            kind: 'disconnected',
            problem: kind === 'connecting' ? NOT_OPENED : undefined,
          }));
        },
      });
      disconnectCurrent.current = disconnect;
      sessionStorage.setItem(storedCodeKey, codeToUse);
    },
    [storedCodeKey, tools],
  );

  useEffect(() => {
    if (storedCode) open(storedCode);
    return () => {
      const disconnect = disconnectCurrent.current;
      disconnectCurrent.current = NOT_CONNECTED;
      disconnect();
    };
  }, [open, storedCode]);

  function onSubmit(event: FormEvent) {
    event.preventDefault();
    try {
      open(code);
      setConnection({ kind: 'connecting' });
    } catch (error) {
      setConnection({ kind: 'disconnected', problem: messageOf(error) });
    }
  }

  function stop() {
    sessionStorage.removeItem(storedCodeKey);
    setConnection({ kind: 'disconnected' });
    disconnectCurrent.current();
  }

  switch (connection.kind) {
    case 'disconnected':
      return (
        <form onSubmit={onSubmit}>
          <label>
            Connection code <input value={code} onChange={(event) => setCode(event.target.value)} />
          </label>
          <button type="submit">Connect</button>
          {connection.problem && <p role="alert">{connection.problem}</p>}
        </form>
      );
    case 'connecting':
    case 'connected':
      return (
        <p>
          <span>
            {connection.kind === 'connected'
              ? 'Connected to chiyogami-mcp. AI agents can read this project, not edit it.'
              : 'Connecting…'}
          </span>
          <button type="button" onClick={stop}>
            Disconnect
          </button>
        </p>
      );
    default: {
      const unreachable: never = connection;
      return unreachable;
    }
  }
}
