import { useRef, useLayoutEffect, useState } from 'react';
import { flushSync } from 'react-dom';
import { LuX } from 'react-icons/lu';
import { Link, useLocation, useMatch, useNavigate } from 'react-router';
import { tv } from 'tailwind-variants/lite';

import { BridgeConnection } from './bridge/BridgeConnection';
import type { RunTool } from './bridge/connectBridge';
import { Autosave, type SaveState } from './editor/autosave';
import { type Asset, listAssets, loadCore, type WasmEditor } from './editor/core';
import { downloadBlob, downloadProject, Files, type FilesHandle, projectName } from './Files';
import { IconButton } from './IconButton';
import { ImageDrawer } from './ImageDrawer';
import { ImagesPage } from './ImagesPage';
import { isPageBlocked } from './isPageBlocked';
import { AddImageDialog, AddMapDialog, type TileSizeOption, tileSizesOf } from './ItemDialogs';
import { pathOf } from './ItemList';
import { MapWorkspace } from './MapWorkspace';
import { Menu } from './Menu';
import { messageOf } from './messageOf';
import { usePanels } from './Panels';
import { useFileDrop } from './useFileDrop';
import { bridgeTools, editorTools, registerEditorTools } from './webmcp/tools';
import { Workspace } from './Workspace';

const NOTICES = { image: noticesOf('image'), map: noticesOf('map') };
const SAVE_PROBLEMS = {
  failed: 'Save failed',
  unavailable: 'Storage unavailable',
  recovery: "Can't open saved data",
};
const saveError = tv({
  base: 'save-error left-(--workspace-gap)',
  variants: {
    isBesideOpen: {
      true: 'right-[calc(var(--side-width)+var(--workspace-gap))]',
      false: 'right-[calc(var(--side-closed-width)+var(--workspace-gap))]',
    },
  },
});
const message = tv({
  base: 'pointer-events-none fixed bottom-3.5 left-1/2 z-2 flex max-h-[25dvh] max-w-[80vw] -translate-x-1/2 items-start gap-2 px-4 py-1.5 [&>button]:pointer-events-auto',
  variants: {
    isNotice: {
      true: 'bg-accent [--color-highlight:white] [--color-line:#ffffff55] [--color-page:#ffffff33] *:text-white',
      false: 'bg-problem-surface',
    },
  },
});

interface Session {
  editor?: WasmEditor;
  save: Autosave;
  items: Asset[];
}

export function App() {
  const [{ isDirty, problem: saveProblem }, setSaveState] = useState<SaveState>({ isDirty: false });
  const [session, setSession] = useState<Session>();
  const { editor, save: openSave } = session ?? {};
  const [problem, setProblem] = useState('');
  const [bridgeProblem, setBridgeProblem] = useState('');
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
  const [bridgeRun, setBridgeRun] = useState<RunTool>();
  useLayoutEffect(() => {
    const save = new Autosave({
      onState: setSaveState,
      onProject: show,
      onEdit: (next) => flushSync(() => show(next)),
    });
    function show(next: WasmEditor) {
      if (next !== open.current && next !== pending.current) {
        pending.current?.free();
        pending.current = next;
      }
      setSession({ editor: next, save, items: listAssets(next) });
    }
    const current = () => (pending.current ? null : open.current);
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
        if (restored) {
          show(restored);
          save.start(restored);
        } else {
          setSession({ save, items: [] });
        }
        setBridgeRun(() => bridgeTools(current, save));
        if (document.modelContext) unregister = registerEditorTools(document.modelContext, editorTools(current));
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
  const mapId = useMatch('/maps/:id')?.params.id;
  const [kind, itemId] = mapId ? (['map', mapId] as const) : (['image', imageId] as const);
  const item = session?.items.find(({ id }) => id === itemId);
  const [page, setPage] = useState<{ item: string; kind: 'waiting' | 'open' }>();
  const arrivalNotice = useRef('');
  useLayoutEffect(() => {
    if (!openSave || !itemId) return;
    void openSave
      .open(itemId, () => setPage({ item: itemId, kind: 'waiting' }))
      .then((outcome) => {
        if (outcome === 'open') setPage({ item: itemId, kind: 'open' });
        else if (outcome) {
          arrivalNotice.current = NOTICES[kind][outcome];
          void navigate('/', { replace: true });
        }
      });
    return () => {
      try {
        openSave.leave();
      } catch (error) {
        arrivalNotice.current = messageOf(error);
      }
      setPage(undefined);
    };
  }, [openSave, kind, itemId, navigate]);
  const [assetDialog, setAssetDialog] = useState<
    { projectId: string; opener: HTMLButtonElement | null } & (
      | { kind: 'image' }
      | { kind: 'map'; tiles: TileSizeOption[] }
    )
  >();
  const isReady = session !== undefined;
  useLayoutEffect(() => {
    if (!isReady) return;
    if (!itemId && location.pathname !== '/') void navigate('/', { replace: true });
    return () => {
      setAssetDialog(undefined);
      setProblem(arrivalNotice.current);
      arrivalNotice.current = '';
    };
  }, [isReady, itemId, location, navigate]);
  if (assetDialog && assetDialog.projectId !== editor?.projectId()) setAssetDialog(undefined);
  const title =
    session && (editor ? [item?.name, projectName(editor), 'chiyogami'].filter(Boolean).join(' – ') : 'chiyogami');
  useLayoutEffect(() => {
    if (title) document.title = title;
  }, [title]);
  const [chosenConsole, setChosenConsole] = useState('');
  const panels = usePanels();
  const [isListing, setListing] = useState(false);
  const files = useRef<FilesHandle>(null);
  const projectButton = useRef<HTMLButtonElement>(null);
  const assetButton = useRef<HTMLButtonElement>(null);
  const isDropOffered = useFileDrop(() => !itemId && files.current !== null && !isPageBlocked(), openDropped);
  function openDropped({ files: dropped, items }: DataTransfer) {
    if (dropped.length > 1) setProblem('Drop one project file at a time.');
    else if ([...items].some((entry) => entry.webkitGetAsEntry()?.isDirectory))
      setProblem('Drop a project file, not a folder.');
    else if (dropped.length) files.current?.openDropped(dropped[0], projectButton.current);
  }
  function openItem(next: Pick<Asset, 'kind' | 'id'>) {
    setAssetDialog(undefined);
    void navigate(pathOf(next));
  }
  function openAddImage(opener: HTMLButtonElement | null) {
    if (!editor) return;
    setProblem('');
    setAssetDialog({ kind: 'image', projectId: editor.projectId(), opener });
  }
  function openAddMap(opener: HTMLButtonElement | null) {
    if (!editor) return;
    const tiles = tileSizesOf(editor);
    setProblem(tiles.length ? '' : 'No image is used as tiles yet. Choose Tiles… on an image first');
    if (tiles.length) setAssetDialog({ kind: 'map', projectId: editor.projectId(), opener, tiles });
  }
  function closeAssetDialog() {
    const opener = assetDialog?.opener;
    setAssetDialog(undefined);
    opener?.focus();
  }
  async function replace(next: WasmEditor, onlyIfEmpty = false) {
    return (await openSave?.replace(next, onlyIfEmpty)) ?? false;
  }
  return (
    <>
      <header className="box-border flex min-h-(--header-height) items-center gap-2 border-b border-[#bfc1c7] bg-white px-6 py-3 whitespace-nowrap narrow:px-3">
        <div className="flex min-w-0 items-center gap-2 overflow-x-auto">
          {session && editor && item ? (
            <>
              <ImageDrawer isOpen={isListing} setOpen={setListing} editor={editor} onError={setProblem} />
              <Link
                className="flex-none max-w-[calc(25vw-5rem)] overflow-hidden text-ellipsis whitespace-nowrap hover:underline focus-visible:underline"
                to="/"
                title={projectName(editor)}
              >
                {projectName(editor)}
              </Link>
              <span aria-hidden="true">/</span>
              <h1 className="min-w-0 overflow-hidden text-ellipsis whitespace-nowrap text-[16px]" title={item.name}>
                {item.name}
              </h1>
              <small className="text-small text-[#555a66] narrow:flex-1 narrow:overflow-hidden narrow:text-ellipsis">
                {item.size}
              </small>
            </>
          ) : (
            <>
              <h1>
                <Link to="/">chiyogami</Link>
              </h1>
              {session && (
                <>
                  <Menu
                    label="Project"
                    trigger="Project"
                    triggerRef={projectButton}
                    groups={[
                      [
                        { label: 'New…', onChoose: (trigger) => files.current?.newProject(trigger) },
                        { label: 'Open…', onChoose: (trigger) => files.current?.openJson(trigger) },
                      ],
                      [
                        {
                          label: 'Rename…',
                          disabled: !editor,
                          onChoose: (trigger) => files.current?.renameProject(trigger),
                        },
                      ],
                      [
                        {
                          label: 'Download',
                          disabled: !editor,
                          onChoose: () => editor && downloadProject(editor, setProblem),
                        },
                      ],
                    ]}
                  />
                  <Menu
                    label="Asset"
                    trigger="Asset"
                    triggerRef={assetButton}
                    disabled={!editor}
                    groups={[
                      [
                        { label: 'Add Image…', onChoose: openAddImage },
                        { label: 'Add Map…', onChoose: openAddMap },
                      ],
                      [{ label: 'Import PNG…', onChoose: (trigger) => files.current?.importPng(trigger) }],
                    ]}
                  />
                  <Files
                    ref={files}
                    editor={editor}
                    replace={replace}
                    save={session.save}
                    fallbackFocus={() => assetButton.current}
                    onError={setProblem}
                  />
                  {editor && assetDialog?.kind === 'image' && (
                    <AddImageDialog
                      editor={editor}
                      save={session.save}
                      onError={setProblem}
                      onAdd={openItem}
                      close={closeAssetDialog}
                    />
                  )}
                  {editor && assetDialog?.kind === 'map' && (
                    <AddMapDialog
                      editor={editor}
                      save={session.save}
                      tiles={assetDialog.tiles}
                      onError={setProblem}
                      onAdd={openItem}
                      close={closeAssetDialog}
                    />
                  )}
                </>
              )}
            </>
          )}
        </div>
        {bridgeRun && <BridgeConnection run={bridgeRun} onError={setBridgeProblem} />}
      </header>
      <main inert={isListing}>
        {((session && saveProblem) || bridgeProblem) && (
          <div className={saveError({ isBesideOpen: panels.side.isOpen })}>
            {session && saveProblem && (
              <>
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
              </>
            )}
            {bridgeProblem && (
              <>
                <p role="alert" tabIndex={0}>
                  {bridgeProblem}
                </p>
                <IconButton label="Dismiss" icon={LuX} size="row" onClick={() => setBridgeProblem('')} />
              </>
            )}
          </div>
        )}
        {problem && (
          <div className={message({ isNotice: isNotice(problem) })}>
            <p role="alert" className="m-0 min-w-0 overflow-auto bg-transparent px-0 py-0.5">
              {problem}
            </p>
            {session && <IconButton label="Dismiss" icon={LuX} size="row" onClick={() => setProblem('')} />}
          </div>
        )}
        {!session && !problem && <p role="status">Loading…</p>}
        {session &&
          (!itemId ? (
            editor ? (
              <ImagesPage
                editor={editor}
                save={session.save}
                items={session.items}
                onAddImage={openAddImage}
                onImportPng={(opener) => files.current?.importPng(opener)}
                onError={setProblem}
              />
            ) : (
              <div className="images-page flex flex-col items-center justify-center gap-4 text-center">
                <p className="m-0 text-[#555c6e]">
                  No project open. Create a new project or open an existing file to get started.
                </p>
                <div className="flex items-center gap-2">
                  <button onClick={({ currentTarget }) => files.current?.newProject(currentTarget)}>New…</button>
                  <button onClick={({ currentTarget }) => files.current?.openJson(currentTarget)}>Open…</button>
                </div>
              </div>
            )
          ) : !editor || !item || page?.item !== itemId || page.kind === 'waiting' ? (
            <p role="status">{page?.item === itemId ? NOTICES[kind].waiting : 'Loading…'}</p>
          ) : item.kind === 'map' ? (
            <MapWorkspace
              onRevision={session.save.changed}
              key={itemId}
              editor={editor}
              items={session.items}
              item={item}
              panels={panels}
              onError={setProblem}
            />
          ) : (
            <Workspace
              onRevision={session.save.changed}
              key={itemId}
              editor={editor}
              item={item}
              chosenConsole={chosenConsole}
              onChooseConsole={setChosenConsole}
              panels={panels}
              onError={setProblem}
            />
          ))}
      </main>
      {isDropOffered && (
        <div className="pointer-events-none fixed inset-0 z-3 grid place-items-center bg-backdrop">
          <p className="m-0 rounded-md border-2 border-dashed border-accent bg-white px-8 py-6 text-[16px]">
            Drop a project file to open it
          </p>
        </div>
      )}
    </>
  );
}

function noticesOf(kind: Asset['kind']) {
  return {
    waiting: `This ${kind} is open in another tab. It will open here when you leave it there.`,
    missing: `This project has no ${kind} at that address.`,
    behind: `The latest saved project could not be brought here. Use Retry before opening this ${kind}.`,
  };
}

function isNotice(problem: string) {
  return Object.values(NOTICES).some((notices) => Object.values(notices).includes(problem));
}

function recoveryBlob(raw: unknown) {
  if (raw instanceof Blob) return raw;
  if (raw instanceof ArrayBuffer || typeof raw === 'string') return new Blob([raw]);
  if (ArrayBuffer.isView(raw)) return new Blob([new Uint8Array(raw.buffer, raw.byteOffset, raw.byteLength).slice()]);
  return new Blob([JSON.stringify(raw)]);
}
