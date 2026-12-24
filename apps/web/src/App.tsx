import { useEffect, useState } from 'react';

import { BridgeConnection } from './bridge/BridgeConnection';
import { messageOf } from './bridge/connectBridge';
import { loadCore, WasmEditor } from './editor/core';
import { registerEditorTools } from './webmcp/tools';
import { Workspace } from './Workspace';

const COLORS = [
  '00000000',
  '181818ff',
  'ffffffff',
  '808080ff',
  '9b2226ff',
  'ef4444ff',
  'f97316ff',
  'facc15ff',
  '84cc16ff',
  '15803dff',
  '14b8a6ff',
  '38bdf8ff',
  '2563ebff',
  '6d28d9ff',
  'ec4899ff',
  '92400eff',
];
const SIZE = 32;
const NAME = 'Untitled';

export function App() {
  const [editor, setEditor] = useState<WasmEditor>();
  const [problem, setProblem] = useState('');
  useEffect(() => {
    let disposed = false;
    let session: WasmEditor | undefined;
    let unregister: (() => void) | undefined;
    loadCore()
      .then(() => {
        if (disposed) return;
        session = new WasmEditor(NAME, SIZE, SIZE, Uint8Array.fromHex(COLORS.join('')));
        setEditor(session);
        if (document.modelContext) unregister = registerEditorTools(document.modelContext);
      })
      .catch((error: unknown) => {
        if (!disposed) setProblem(messageOf(error));
      });
    return () => {
      disposed = true;
      unregister?.();
      session?.free();
    };
  }, []);
  return (
    <main>
      <header>
        <h1>chiyogami</h1>
        <strong>{NAME}</strong>
        {editor && <BridgeConnection />}
      </header>
      {problem && <p role="alert">{problem}</p>}
      {editor && <Workspace colors={COLORS} editor={editor} size={SIZE} onError={setProblem} />}
    </main>
  );
}
