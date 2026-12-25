import { useCallback, useRef, useLayoutEffect, useState } from 'react';

import { BridgeConnection } from './bridge/BridgeConnection';
import { messageOf } from './bridge/connectBridge';
import { Autosave, type SaveState } from './editor/autosave';
import { loadCore, WasmEditor } from './editor/core';
import { downloadBlob, Files, DEFAULTS } from './Files';
import { registerEditorTools } from './webmcp/tools';
import { Workspace } from './Workspace';

const SAVE_LABELS = {
  empty: 'Not saved yet',
  dirty: 'Unsaved',
  saving: 'Saving…',
  failed: 'Save failed',
  unavailable: 'Storage unavailable',
  recovery: "Can't open saved data",
};

export function App() {
  const prepare = useRef<() => boolean>(null);
  const [status, setStatus] = useState<SaveState>();
  const [session, setSession] = useState<{ editor: WasmEditor; id: number; save: Autosave }>();
  const editor = session?.editor;
  const pending = useRef<WasmEditor | null>(null);
  const install = useCallback((next: WasmEditor, save: Autosave, initial: Parameters<Autosave['attach']>[1]) => {
    save.attach(next, initial);
    pending.current = next;
    setSession((previous) => ({ editor: next, save, id: (previous?.id ?? 0) + 1 }));
  }, []);
  useLayoutEffect(() => {
    pending.current = null;
    return () => editor?.free();
  }, [editor]);
  const [problem, setProblem] = useState('');
  useLayoutEffect(() => {
    const save = new Autosave(setStatus);
    let disposed = false;
    let unregister: (() => void) | undefined;
    loadCore()
      .then(async () => {
        if (disposed) return;
        const restored = await save.restore();
        if (disposed) {
          restored?.free();
          return;
        }
        install(
          restored ??
            new WasmEditor(
              DEFAULTS.name,
              DEFAULTS.width,
              DEFAULTS.height,
              Uint8Array.fromHex(DEFAULTS.colors.join('')),
            ),
          save,
          restored ? 'saved' : 'empty',
        );
        if (document.modelContext) unregister = registerEditorTools(document.modelContext);
        if (disposed) unregister?.();
      })
      .catch((error: unknown) => {
        if (!disposed) setProblem(messageOf(error));
      });
    return () => {
      disposed = true;
      save.dispose();
      pending.current?.free();
      pending.current = null;
      unregister?.();
    };
  }, [install]);
  const label = saveLabel(status);
  return (
    <main>
      <header>
        <h1>chiyogami</h1>
        {session && (
          <Files
            editor={session.editor}
            replace={(next) => install(next, session.save, 'replace')}
            prepare={prepare}
            onError={setProblem}
          />
        )}
        <span role="status" title={label}>
          {label}
        </span>
        {editor && <BridgeConnection />}
      </header>
      {session && status && 'reason' in status && (
        <div className="save-error">
          <span tabIndex={0}>{status.reason}</span>
          {status.kind !== 'recovery' ? (
            <button onClick={() => void session.save.retry()}>Retry</button>
          ) : (
            <>
              <button
                onClick={() => {
                  try {
                    downloadBlob(recoveryBlob(status.raw), 'autosave.chiyogami.json');
                  } catch (error) {
                    setProblem(messageOf(error));
                  }
                }}
              >
                Download saved data
              </button>
              <button onClick={() => void session.save.discard()}>
                {status.dirty ? 'Delete saved data and keep current edits' : 'Delete saved data and start fresh'}
              </button>
            </>
          )}
        </div>
      )}
      {problem && <p role="alert">{problem}</p>}
      {session && (
        <Workspace
          onRevision={session.save.changed}
          key={session.id}
          prepare={prepare}
          editor={session.editor}
          onError={setProblem}
        />
      )}
    </main>
  );
}

function saveLabel(state?: SaveState) {
  if (!state) return 'Loading…';
  if (state.kind === 'saved') return `Saved · revision ${state.revision}`;
  return SAVE_LABELS[state.kind];
}

function recoveryBlob(raw: unknown) {
  if (raw instanceof Blob) return raw;
  if (raw instanceof ArrayBuffer || typeof raw === 'string') return new Blob([raw]);
  if (ArrayBuffer.isView(raw)) {
    const bytes = new Uint8Array(raw.buffer, raw.byteOffset, raw.byteLength);
    return new Blob([
      bytes.buffer instanceof ArrayBuffer
        ? new Uint8Array(bytes.buffer, bytes.byteOffset, bytes.byteLength)
        : bytes.slice(),
    ]);
  }
  return new Blob([JSON.stringify(raw)]);
}
