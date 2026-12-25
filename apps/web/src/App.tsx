import { useCallback, useRef, useLayoutEffect, useEffect, useState } from 'react';

import { BridgeConnection } from './bridge/BridgeConnection';
import { messageOf } from './bridge/connectBridge';
import { loadCore, WasmEditor } from './editor/core';
import { Files, DEFAULTS } from './Files';
import { registerEditorTools } from './webmcp/tools';
import { Workspace } from './Workspace';

export function App() {
  const prepare = useRef<() => boolean>(null);
  const [session, setSession] = useState<{ editor: WasmEditor; id: number }>();
  const editor = session?.editor;
  const pending = useRef<WasmEditor | null>(null);
  const install = useCallback((next: WasmEditor) => {
    pending.current = next;
    setSession((previous) => ({ editor: next, id: (previous?.id ?? 0) + 1 }));
  }, []);
  useLayoutEffect(() => {
    pending.current = null;
    return () => editor?.free();
  }, [editor]);
  const [problem, setProblem] = useState('');
  useEffect(() => {
    let disposed = false;
    let unregister: (() => void) | undefined;
    loadCore()
      .then(() => {
        if (disposed) return;
        install(
          new WasmEditor(DEFAULTS.name, DEFAULTS.width, DEFAULTS.height, Uint8Array.fromHex(DEFAULTS.colors.join(''))),
        );
        if (document.modelContext) unregister = registerEditorTools(document.modelContext);
        if (disposed) unregister?.();
      })
      .catch((error: unknown) => {
        if (!disposed) setProblem(messageOf(error));
      });
    return () => {
      disposed = true;
      pending.current?.free();
      pending.current = null;
      unregister?.();
    };
  }, [install]);
  return (
    <main>
      <header>
        <h1>chiyogami</h1>
        {session && <Files editor={session.editor} replace={install} prepare={prepare} onError={setProblem} />}
        {editor && <BridgeConnection />}
      </header>
      {problem && <p role="alert">{problem}</p>}
      {session && <Workspace key={session.id} prepare={prepare} editor={session.editor} onError={setProblem} />}
    </main>
  );
}
