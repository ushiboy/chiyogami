import { useCallback, useRef, useLayoutEffect, useState } from 'react';
import { Link, useMatch, useNavigate } from 'react-router';

import { BridgeConnection } from './bridge/BridgeConnection';
import { Autosave, type SaveState } from './editor/autosave';
import { loadCore, WasmEditor } from './editor/core';
import { downloadBlob, Files, DEFAULTS, projectName, SaveProject } from './Files';
import { IMAGE_ROUTE, imagePath, ImagesPage } from './ImagesPage';
import { messageOf } from './messageOf';
import { editorTools, registerEditorTools } from './webmcp/tools';
import { Workspace } from './Workspace';

const MISSING_IMAGE = 'This project has no image at that address.';
const SAVE_PROBLEMS = {
  failed: 'Save failed',
  unavailable: 'Storage unavailable',
  recovery: "Can't open saved data",
};

export function App() {
  const [status, setStatus] = useState<SaveState>();
  const [session, setSession] = useState<{ editor: WasmEditor; id: number; save: Autosave }>();
  const editor = session?.editor;
  const pending = useRef<WasmEditor | null>(null);
  const install = useCallback((next: WasmEditor, save: Autosave, initial: Parameters<Autosave['attach']>[1]) => {
    save.attach(next, initial);
    pending.current = next;
    setSession((previous) => ({ editor: next, save, id: (previous?.id ?? 0) + 1 }));
  }, []);
  const [problem, setProblem] = useState('');
  const imageAddress = useMatch(IMAGE_ROUTE);
  const editing = session && imageAddress?.params.id === session.editor.imageId() ? session : undefined;
  useLayoutEffect(
    () => () => {
      setProblem('');
      editing?.editor.leaveImage();
      editing?.save.changed(editing.editor.revision());
    },
    [editing],
  );
  const open = useRef<WasmEditor | null>(null);
  useLayoutEffect(() => {
    pending.current = null;
    open.current = editor ?? null;
    return () => {
      open.current = null;
      editor?.free();
    };
  }, [editor]);
  const [tools, setTools] = useState<ReturnType<typeof editorTools>>();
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
        const pageTools = editorTools(() => (pending.current ? null : open.current));
        setTools(pageTools);
        if (document.modelContext) unregister = registerEditorTools(document.modelContext, pageTools);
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
  const navigate = useNavigate();
  const isImagesAddress = useMatch('/') !== null;
  const name = session && projectName(session.editor);
  useLayoutEffect(() => {
    if (name) document.title = `${name} – chiyogami`;
  }, [name]);
  function replace(next: WasmEditor, opensImage: boolean) {
    if (!session) return;
    install(next, session.save, 'replace');
    if (opensImage) void navigate(imagePath(next));
  }
  return (
    <main>
      <header>
        <h1>
          <Link to="/">chiyogami</Link>
        </h1>
        {session &&
          (editing ? (
            <>
              <Link className="button" to="/">
                ← Images
              </Link>
              <strong title={name}>{name}</strong>
              <small>
                {editing.editor.width()} × {editing.editor.height()} px
              </small>
            </>
          ) : (
            <>
              <Files actions={['new', 'JSON']} editor={session.editor} replace={replace} onError={setProblem} />
              <SaveProject editor={session.editor} onError={setProblem} />
            </>
          ))}
        {tools && <BridgeConnection tools={tools} />}
      </header>
      {session && status && 'reason' in status && (
        <div className="save-error">
          <p role="alert" tabIndex={0}>
            <strong>{SAVE_PROBLEMS[status.kind]}</strong> <span>{status.reason}</span>
          </p>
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
      {problem && (
        <p role="alert" className={problem === MISSING_IMAGE ? 'notice' : undefined}>
          {problem}
        </p>
      )}
      {!session && !problem && <p role="status">Loading…</p>}
      {editing && (
        <Workspace onRevision={editing.save.changed} key={editing.id} editor={editing.editor} onError={setProblem} />
      )}
      {session && !editing && (
        <>
          {!isImagesAddress && <ShowImages isMissing={imageAddress !== null} onError={setProblem} />}
          <ImagesPage sessionId={session.id} editor={session.editor} replace={replace} onError={setProblem} />
        </>
      )}
    </main>
  );
}

interface ShowImagesProps {
  isMissing: boolean;
  onError: (message: string) => void;
}
function ShowImages({ isMissing, onError }: ShowImagesProps) {
  const navigate = useNavigate();
  useLayoutEffect(() => {
    if (isMissing) onError(MISSING_IMAGE);
    void navigate('/', { replace: true });
  }, [isMissing, onError, navigate]);
  return null;
}

function recoveryBlob(raw: unknown) {
  if (raw instanceof Blob) return raw;
  if (raw instanceof ArrayBuffer || typeof raw === 'string') return new Blob([raw]);
  if (ArrayBuffer.isView(raw)) return new Blob([new Uint8Array(raw.buffer, raw.byteOffset, raw.byteLength).slice()]);
  return new Blob([JSON.stringify(raw)]);
}
