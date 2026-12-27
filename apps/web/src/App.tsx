import { useRef, useLayoutEffect, useState } from 'react';
import { Link, useLocation, useMatch, useNavigate } from 'react-router';

import { BridgeConnection } from './bridge/BridgeConnection';
import { Autosave, type SaveState } from './editor/autosave';
import { type Item, listItems, loadCore, WasmEditor } from './editor/core';
import { downloadBlob, Files, DEFAULTS, projectName, SaveProject } from './Files';
import { ImageDrawer } from './ImageDrawer';
import { ImagesPage } from './ImagesPage';
import { pathOf } from './ItemList';
import { messageOf } from './messageOf';
import { editorTools, registerEditorTools } from './webmcp/tools';
import { Workspace } from './Workspace';

const WAITING = 'This image is open in another tab. It will open here when you leave it there.';
const NOT_OPENED = {
  missing: 'This project has no image at that address.',
  behind: 'The latest saved project could not be brought here. Use Retry before opening this image.',
};
const SAVE_PROBLEMS = {
  failed: 'Save failed',
  unavailable: 'Storage unavailable',
  recovery: "Can't open saved data",
};

interface Session {
  editor: WasmEditor;
  save: Autosave;
  items: Item[];
}

export function App() {
  const [{ isDirty, problem: saveProblem }, setSaveState] = useState<SaveState>({ isDirty: false });
  const [session, setSession] = useState<Session>();
  const { editor, save: openSave } = session ?? {};
  const [problem, setProblem] = useState('');
  const pending = useRef<WasmEditor | null>(null);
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
    const save = new Autosave({
      onState: setSaveState,
      onProject: show,
    });
    function show(next: WasmEditor) {
      if (next !== open.current && next !== pending.current) {
        pending.current?.free();
        pending.current = next;
      }
      setSession({ editor: next, save, items: listItems(next) });
    }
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
        const first =
          restored ??
          new WasmEditor(DEFAULTS.name, DEFAULTS.width, DEFAULTS.height, Uint8Array.fromHex(DEFAULTS.colors.join('')));
        show(first);
        save.start(first);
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
  }, []);
  const navigate = useNavigate();
  const location = useLocation();
  const imageId = useMatch('/images/:id')?.params.id;
  const image = session?.items.find(({ kind, id }) => kind === 'image' && id === imageId);
  const [page, setPage] = useState<{ image: string; kind: 'waiting' | 'open' }>();
  const arrivalNotice = useRef('');
  useLayoutEffect(() => {
    if (!openSave || !imageId) return;
    void openSave
      .open(imageId, () => setPage({ image: imageId, kind: 'waiting' }))
      .then((outcome) => {
        if (outcome === 'open') setPage({ image: imageId, kind: 'open' });
        else if (outcome) {
          arrivalNotice.current = NOT_OPENED[outcome];
          void navigate('/', { replace: true });
        }
      });
    return () => {
      openSave.leave();
      setPage(undefined);
    };
  }, [openSave, imageId, navigate]);
  const isReady = editor !== undefined;
  useLayoutEffect(() => {
    if (!isReady) return;
    if (!imageId && location.pathname !== '/') void navigate('/', { replace: true });
    return () => {
      setProblem(arrivalNotice.current);
      arrivalNotice.current = '';
    };
  }, [isReady, imageId, location, navigate]);
  const title = editor && [image?.name, projectName(editor), 'chiyogami'].filter(Boolean).join(' – ');
  useLayoutEffect(() => {
    if (title) document.title = title;
  }, [title]);
  const [isListing, setListing] = useState(false);
  function openImage(id: string) {
    void navigate(pathOf({ kind: 'image', id }));
  }
  async function replace(next: WasmEditor, opensImage: boolean) {
    const [first] = next.images();
    await openSave?.replace(next);
    if (opensImage) openImage(first);
  }
  return (
    <>
      <header>
        {session && image ? (
          <>
            <ImageDrawer isOpen={isListing} setOpen={setListing} editor={session.editor} onError={setProblem} />
            <Link className="project-name" to="/" title={projectName(session.editor)}>
              {projectName(session.editor)}
            </Link>
            <span aria-hidden="true">/</span>
            <h1 className="image-name" title={image.name}>
              {image.name}
            </h1>
            <small>
              {image.width} × {image.height} px
            </small>
          </>
        ) : (
          <>
            <h1>
              <Link to="/">chiyogami</Link>
            </h1>
            {session && (
              <>
                <Files
                  actions={['new', 'JSON']}
                  editor={session.editor}
                  replace={replace}
                  save={session.save}
                  onError={setProblem}
                />
                <SaveProject editor={session.editor} onError={setProblem} />
              </>
            )}
          </>
        )}
        {tools && <BridgeConnection tools={tools} />}
      </header>
      <main inert={isListing}>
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
                  {isDirty ? 'Delete saved data and keep current edits' : 'Delete saved data and start fresh'}
                </button>
              </>
            )}
          </div>
        )}
        {problem && (
          <p role="alert" className={Object.values(NOT_OPENED).includes(problem) ? 'notice' : undefined}>
            {problem}
          </p>
        )}
        {!session && !problem && <p role="status">Loading…</p>}
        {session &&
          (!imageId ? (
            <ImagesPage
              editor={session.editor}
              save={session.save}
              items={session.items}
              onAdd={openImage}
              replace={replace}
              onError={setProblem}
            />
          ) : page?.image === imageId && page.kind === 'open' ? (
            <Workspace
              onRevision={session.save.changed}
              key={imageId}
              editor={session.editor}
              image={imageId}
              onError={setProblem}
            />
          ) : (
            <p role="status">{page?.image === imageId ? WAITING : 'Loading…'}</p>
          ))}
      </main>
    </>
  );
}

function recoveryBlob(raw: unknown) {
  if (raw instanceof Blob) return raw;
  if (raw instanceof ArrayBuffer || typeof raw === 'string') return new Blob([raw]);
  if (ArrayBuffer.isView(raw)) return new Blob([new Uint8Array(raw.buffer, raw.byteOffset, raw.byteLength).slice()]);
  return new Blob([JSON.stringify(raw)]);
}
