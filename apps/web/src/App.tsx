import { useCallback, useRef, useLayoutEffect, useState } from 'react';
import { Link, useLocation, useMatch, useNavigate } from 'react-router';

import { BridgeConnection } from './bridge/BridgeConnection';
import { Autosave, type SaveProblem } from './editor/autosave';
import { type ImageSummary, listImages, loadCore, WasmEditor } from './editor/core';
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

interface Session {
  editor: WasmEditor;
  save: Autosave;
  images: ImageSummary[];
  timesRead: number;
}

export function App() {
  const [saveProblem, setSaveProblem] = useState<SaveProblem>();
  const [session, setSession] = useState<Session>();
  const { editor, save: openSave } = session ?? {};
  const pending = useRef<WasmEditor | null>(null);
  const install = useCallback((next: WasmEditor, save: Autosave, initial: Parameters<Autosave['attach']>[1]) => {
    save.attach(next, initial);
    pending.current = next;
    setSession({ editor: next, save, images: listImages(next), timesRead: 0 });
  }, []);
  const readAgain = useCallback(() => {
    if (!editor || !openSave) return;
    openSave.changed(editor.revision());
    const images = listImages(editor);
    setSession((current) => current && { ...current, images, timesRead: current.timesRead + 1 });
  }, [editor, openSave]);
  const [problem, setProblem] = useState('');
  const imageAddress = useMatch(IMAGE_ROUTE);
  const image = session?.images.find(({ id }) => id === imageAddress?.params.id);
  const imageId = image?.id;
  useLayoutEffect(
    () => () => {
      if (!imageId) return;
      editor?.leaveImage();
      readAgain();
    },
    [editor, imageId, readAgain],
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
    if (!editor) return;
    const isMisplaced = !imageId && location.pathname !== '/';
    if (isMisplaced) void navigate('/', { replace: true });
    return () => setProblem(isMisplaced && imageAddress ? MISSING_IMAGE : '');
  }, [editor, imageAddress, imageId, location, navigate]);
  const title = editor && [image?.name, projectName(editor), 'chiyogami'].filter(Boolean).join(' – ');
  useLayoutEffect(() => {
    if (title) document.title = title;
  }, [title]);
  function openImage(id: string) {
    void navigate(imagePath(id));
  }
  function replace(next: WasmEditor, opensImage: boolean) {
    if (!session) return;
    install(next, session.save, 'replace');
    if (opensImage) openImage(next.images()[0]);
  }
  return (
    <main>
      <header>
        <h1>
          <Link to="/">chiyogami</Link>
        </h1>
        {session &&
          (image ? (
            <>
              <Link className="button" to="/">
                ← Images
              </Link>
              <strong title={image.name}>{image.name}</strong>
              <small>
                {image.width} × {image.height} px
              </small>
            </>
          ) : (
            <>
              <Files
                actions={['new', 'JSON']}
                editor={session.editor}
                replace={replace}
                onChange={readAgain}
                onError={setProblem}
              />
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
      {session &&
        (image ? (
          <Workspace
            onRevision={session.save.changed}
            key={`${image.id} ${session.timesRead}`}
            editor={session.editor}
            image={image.id}
            onError={setProblem}
          />
        ) : (
          <ImagesPage
            editor={session.editor}
            images={session.images}
            onChange={readAgain}
            onAdd={openImage}
            replace={replace}
            onError={setProblem}
          />
        ))}
    </main>
  );
}

function recoveryBlob(raw: unknown) {
  if (raw instanceof Blob) return raw;
  if (raw instanceof ArrayBuffer || typeof raw === 'string') return new Blob([raw]);
  if (ArrayBuffer.isView(raw)) return new Blob([new Uint8Array(raw.buffer, raw.byteOffset, raw.byteLength).slice()]);
  return new Blob([JSON.stringify(raw)]);
}
