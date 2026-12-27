import { useCallback, useMemo, useRef, useLayoutEffect, useState } from 'react';
import { Link, useLocation, useMatch, useNavigate } from 'react-router';

import { BridgeConnection } from './bridge/BridgeConnection';
import { Autosave, type SaveProblem } from './editor/autosave';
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
  const [saveProblem, setSaveProblem] = useState<SaveProblem>();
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
  const image = session?.editor.images().find((id) => id === imageAddress?.params.id);
  const editing = useMemo(() => (session && image ? { ...session, image } : undefined), [session, image]);
  const [timesLeft, setTimesLeft] = useState(0);
  useLayoutEffect(
    () => () => {
      if (!editing) return;
      editing.editor.leaveImage();
      editing.save.changed(editing.editor.revision());
      setTimesLeft((times) => times + 1);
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
    const save = new Autosave((state) => setSaveProblem('reason' in state ? state : undefined));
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
          'clean',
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
  const location = useLocation();
  useLayoutEffect(() => {
    if (!session) return;
    const isMisplaced = !editing && location.pathname !== '/';
    if (isMisplaced) void navigate('/', { replace: true });
    return () => setProblem(isMisplaced && imageAddress ? MISSING_IMAGE : '');
  }, [editing, imageAddress, location, navigate, session]);
  const name = session && projectName(session.editor);
  useLayoutEffect(() => {
    if (name) document.title = `${name} – chiyogami`;
  }, [name]);
  function replace(next: WasmEditor, opensImage: boolean) {
    if (!session) return;
    install(next, session.save, 'replace');
    if (opensImage) void navigate(imagePath(next.images()[0]));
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
                {editing.editor.width(editing.image)} × {editing.editor.height(editing.image)} px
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
      {session && saveProblem && (
        <div className="save-error">
          <p role="alert" tabIndex={0}>
            <strong>{SAVE_PROBLEMS[saveProblem.kind]}</strong> <span>{saveProblem.reason}</span>
          </p>
          {saveProblem.kind !== 'recovery' ? (
            <button onClick={() => void session.save.retry()}>Retry</button>
          ) : (
            <>
              <button
                onClick={() => {
                  try {
                    downloadBlob(recoveryBlob(saveProblem.raw), 'autosave.chiyogami.json');
                  } catch (error) {
                    setProblem(messageOf(error));
                  }
                }}
              >
                Download saved data
              </button>
              <button onClick={() => void session.save.discard()}>
                {saveProblem.dirty ? 'Delete saved data and keep current edits' : 'Delete saved data and start fresh'}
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
        <Workspace
          onRevision={editing.save.changed}
          key={`${editing.image} ${timesLeft}`}
          editor={editing.editor}
          image={editing.image}
          onError={setProblem}
        />
      )}
      {session && !editing && (
        <ImagesPage sessionId={session.id} editor={session.editor} replace={replace} onError={setProblem} />
      )}
    </main>
  );
}

function recoveryBlob(raw: unknown) {
  if (raw instanceof Blob) return raw;
  if (raw instanceof ArrayBuffer || typeof raw === 'string') return new Blob([raw]);
  if (ArrayBuffer.isView(raw)) return new Blob([new Uint8Array(raw.buffer, raw.byteOffset, raw.byteLength).slice()]);
  return new Blob([JSON.stringify(raw)]);
}
