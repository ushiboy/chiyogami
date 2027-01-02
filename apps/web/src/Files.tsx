import {
  useCallback,
  useEffect,
  useImperativeHandle,
  useLayoutEffect,
  useRef,
  useState,
  type FormEvent,
  type ReactNode,
  type Ref,
} from 'react';

import type { Autosave } from './editor/autosave';
import { listImages, WasmEditor } from './editor/core';
import { messageOf } from './messageOf';
import { PictureCanvas } from './PictureCanvas';
import { useAttempt } from './useAttempt';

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
export const DEFAULTS = { name: 'Untitled', width: 32, height: 32, colors: COLORS };
const LONGEST_STEM = 60;
const FORMATS = {
  JSON: { accept: '.json,application/json', check: WasmEditor.checkJsonSize },
  PNG: { accept: '.png,image/png', check: WasmEditor.checkPngSize },
} as const;
const TITLES = { new: 'New project', import: 'Import PNG', rename: 'Rename project', replace: 'Replace project' };
const IMPORT_PICTURE = { width: 446, height: 192 };
type Format = keyof typeof FORMATS;
type OfProject = { projectId: string | undefined };
type Imported = OfProject & { kind: 'import'; png: WasmEditor; change: string; removed: string | undefined };
type Creation = { kind: 'new' };
type Renaming = OfProject & { kind: 'rename' };
type Replacement = OfProject & { kind: 'replace'; name: string };
export interface FilesHandle {
  newProject: (opener: HTMLButtonElement | null) => void;
  openJson: (opener: HTMLButtonElement | null) => void;
  openDropped: (file: File, opener: HTMLButtonElement | null) => void;
  renameProject: (opener: HTMLButtonElement | null) => void;
  importPng: (opener: HTMLButtonElement | null) => void;
}
export interface Props {
  ref?: Ref<FilesHandle>;
  replace: (next: WasmEditor, onlyIfEmpty?: boolean) => Promise<boolean>;
  editor?: WasmEditor;
  save: Autosave;
  fallbackFocus?: () => HTMLElement | null;
  onError: (message: string) => void;
}
export function Files({ ref, editor, save, fallbackFocus, onError, replace }: Props) {
  const request = useRef(0);
  const dialog = useRef<HTMLDialogElement>(null);
  const opener = useRef<HTMLButtonElement | null>(null);
  const candidate = useRef<WasmEditor | null>(null);
  const jsonInput = useRef<HTMLInputElement>(null);
  const pngInput = useRef<HTMLInputElement>(null);
  const [mode, setMode] = useState<'Reading JSON' | 'Reading PNG' | Creation | Imported | Renaming | Replacement>();
  const [issue, setIssue] = useState('');
  const { attempt, isBusy } = useAttempt(onError);
  useImperativeHandle(ref, () => ({
    newProject: (button) => openDialog({ kind: 'new' }, button),
    openJson: (button) => {
      begin(button);
      jsonInput.current?.click();
    },
    openDropped: (file, button) => {
      begin(button);
      void open(file, 'JSON');
    },
    renameProject: (button) => {
      if (editor) openDialog({ kind: 'rename', projectId: editor.projectId() }, button);
    },
    importPng: (button) => {
      if (!editor) return;
      begin(button);
      pngInput.current?.click();
    },
  }));
  const drop = useCallback(() => {
    request.current++;
    candidate.current?.free();
    candidate.current = null;
  }, []);
  useLayoutEffect(() => drop, [drop]);
  useLayoutEffect(() => {
    if (!isBusy.current && isOutdated()) close();
  });
  function begin(button: HTMLButtonElement | null) {
    onError('');
    opener.current = button;
  }
  function openDialog(nextMode: Creation | Renaming, button: HTMLButtonElement | null) {
    begin(button);
    setIssue('');
    setMode(nextMode);
    dialog.current?.showModal();
  }
  function isOutdated() {
    return typeof mode === 'object' && 'projectId' in mode && mode.projectId !== save.projectId;
  }
  function report(message: string) {
    if (!message || !isOutdated()) return setIssue(message);
    close();
    onError(message);
  }
  function close() {
    drop();
    dialog.current?.close();
    setMode(undefined);
    setIssue('');
    (opener.current?.isConnected ? opener.current : fallbackFocus?.())?.focus();
  }
  function cancelUnlessBusy() {
    if (!isBusy.current) close();
  }
  async function open(file: File, format: Format) {
    const id = ++request.current;
    const { projectId } = save;
    try {
      FORMATS[format].check(file.size);
      setMode(`Reading ${format}`);
      dialog.current?.showModal();
      const bytes = await file.arrayBuffer();
      if (id !== request.current) return;
      const data = new Uint8Array(bytes);
      if (format === 'PNG') {
        const result = WasmEditor.importPng(file.name.replace(/\.png$/i, '') || DEFAULTS.name, data);
        const change = result.change(),
          removed = result.removed();
        const png = result.intoEditor();
        candidate.current = png;
        setMode({ kind: 'import', projectId, png, change, removed });
      } else {
        const next = WasmEditor.openJson(data);
        if (editor) confirmReplacing(next);
        else {
          candidate.current = next;
          await attempt(
            () => handOver((taken) => replace(taken, true)),
            (message) => {
              if (!message) return;
              close();
              onError(message);
            },
          );
        }
      }
    } catch (error) {
      if (id !== request.current) return;
      close();
      onError(messageOf(error));
    }
  }
  function create(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    try {
      const next = new WasmEditor(String(new FormData(event.currentTarget).get('name')));
      if (editor) confirmReplacing(next);
      else {
        candidate.current = next;
        void attempt(() => handOver((taken) => replace(taken, true)), setIssue);
      }
    } catch (error) {
      setIssue(messageOf(error));
    }
  }
  function rename(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const name = String(new FormData(event.currentTarget).get('name'));
    void attempt(async () => {
      await save.change((project) => project.renameProject(name));
      close();
    }, report);
  }
  function confirmReplacing(next: WasmEditor) {
    candidate.current = next;
    setIssue('');
    setMode({ kind: 'replace', projectId: save.projectId, name: projectName(next) });
  }
  async function add(png: WasmEditor) {
    await save.change((project) => project.addFirstImageOf(png));
    png.free();
  }
  async function handOver(take: (next: WasmEditor) => Promise<boolean | void>) {
    const id = request.current;
    const next = candidate.current;
    if (!next) return;
    candidate.current = null;
    let done: boolean | void;
    try {
      done = await take(next);
    } catch (error) {
      if (id === request.current) candidate.current = next;
      else next.free();
      throw error;
    }
    if (done === false) {
      if (id === request.current && save.projectId !== undefined) confirmReplacing(next);
      else {
        next.free();
        if (id === request.current) close();
      }
      return;
    }
    close();
  }
  function namingOf(kind: keyof typeof TITLES) {
    if (kind === 'new') return { title: TITLES.new, action: 'Create', name: DEFAULTS.name };
    if (kind === 'rename' && editor) return { title: TITLES.rename, action: 'Rename', name: editor.name() };
  }
  const kind = typeof mode === 'object' ? mode.kind : undefined;
  const naming = kind && namingOf(kind);
  const problem = issue && <p role="alert">{issue}</p>;
  return (
    <>
      <FileInput ref={jsonInput} format="JSON" onChoose={open} />
      <FileInput ref={pngInput} format="PNG" onChoose={open} />
      <dialog
        ref={dialog}
        aria-label={typeof mode === 'object' ? TITLES[mode.kind] : mode}
        onCancel={(event) => {
          event.preventDefault();
          cancelUnlessBusy();
        }}
      >
        {typeof mode === 'string' && <p>{mode}…</p>}
        {naming && (
          <form onSubmit={kind === 'new' ? create : rename}>
            <h2>{naming.title}</h2>
            <label>
              Name
              <input autoFocus name="name" defaultValue={naming.name} />
            </label>
            {problem}
            <div className="dialog-actions">
              <button type="button" onClick={cancelUnlessBusy}>
                Cancel
              </button>
              <button>{naming.action}</button>
            </div>
          </form>
        )}
        {typeof mode === 'object' && mode.kind === 'import' && (
          <>
            <h2>{TITLES.import}</h2>
            <PngPreview {...mode} onError={setIssue} />
            <p>Adding it keeps the other images as they are. It has its own palette.</p>
            {problem}
            <div className="dialog-actions">
              <button onClick={() => confirmReplacing(mode.png)}>Open as new project…</button>
              <button onClick={cancelUnlessBusy}>Cancel</button>
              <button autoFocus onClick={() => void attempt(() => handOver(add), report)}>
                Add to this project
              </button>
            </div>
          </>
        )}
        {typeof mode === 'object' && mode.kind === 'replace' && editor && (
          <Confirmation
            question="Replace current project?"
            action="Replace"
            editor={editor}
            onConfirm={() => void attempt(() => handOver(replace), report)}
            onCancel={cancelUnlessBusy}
          >
            <dl>
              <dt>Current project</dt>
              <dd dir="auto">{projectName(editor)}</dd>
              <dt>New project</dt>
              <dd dir="auto">{mode.name}</dd>
            </dl>
            <p>
              Replacing the current project can’t be undone. Download saves the current project without replacing it.
            </p>
            {problem}
          </Confirmation>
        )}
        {typeof mode === 'string' && (
          <button autoFocus onClick={cancelUnlessBusy}>
            Cancel
          </button>
        )}
      </dialog>
    </>
  );
}

interface FileInputProps {
  ref: Ref<HTMLInputElement>;
  format: Format;
  onChoose: (file: File, format: Format) => Promise<void>;
}
function FileInput({ ref, format, onChoose }: FileInputProps) {
  return (
    <input
      hidden
      type="file"
      aria-label={`Project ${format}`}
      accept={FORMATS[format].accept}
      ref={ref}
      onChange={(event) => {
        const file = event.currentTarget.files?.[0];
        event.currentTarget.value = '';
        if (file) void onChoose(file, format);
      }}
    />
  );
}

export function ImageFields({ name, colors }: { name: string; colors: string[] }) {
  return (
    <>
      <label>
        Name
        <input autoFocus name="name" defaultValue={name} />
      </label>
      <label>
        Width
        <input name="width" type="number" step="any" defaultValue={DEFAULTS.width} />
      </label>
      <label>
        Height
        <input name="height" type="number" step="any" defaultValue={DEFAULTS.height} />
      </label>
      <label>
        Palette (RRGGBBAA)
        <textarea name="palette" defaultValue={colors.join(' ')} />
      </label>
    </>
  );
}

export function imageFields(form: FormData): Parameters<WasmEditor['addImage']> {
  return [
    String(form.get('name')),
    Number(form.get('width')),
    Number(form.get('height')),
    Uint8Array.fromHex(String(form.get('palette')).replaceAll(/\s/g, '')),
  ];
}

interface ConfirmationProps {
  question: string;
  action: string;
  editor: WasmEditor;
  onConfirm: () => void;
  onCancel: () => void;
  children: ReactNode;
}
export function Confirmation({ question, action, editor, onConfirm, onCancel, children }: ConfirmationProps) {
  const [issue, setIssue] = useState('');
  const cancel = useRef<HTMLButtonElement>(null);
  useEffect(() => cancel.current?.focus(), []);
  return (
    <>
      <h2>{question}</h2>
      {children}
      {issue && <p role="alert">{issue}</p>}
      <div className="dialog-actions">
        <button onClick={() => downloadProject(editor, setIssue)}>Download</button>
        <button ref={cancel} onClick={onCancel}>
          Cancel
        </button>
        <button className="danger" onClick={onConfirm}>
          {action}
        </button>
      </div>
    </>
  );
}

export function downloadProject(editor: WasmEditor, onError: (message: string) => void) {
  try {
    const blob = new Blob([new Uint8Array(editor.json())], { type: 'application/json' });
    downloadBlob(blob, fileStem(editor.name()) + '.chiyogami.json');
    onError('');
  } catch (error) {
    onError(messageOf(error));
  }
}

function PngPreview({ png, change, removed, onError }: Omit<Imported, 'kind'> & Pick<Props, 'onError'>) {
  const [{ id, name, width, height }] = listImages(png);
  const colors = png.colors(id).length / 4;
  return (
    <>
      <div className="png-preview">
        <PictureCanvas
          label="PNG preview"
          width={width}
          height={height}
          box={IMPORT_PICTURE}
          pixels={() => png.frameRgba(id, 0)}
          onError={onError}
        />
      </div>
      <p>
        <strong>{name}</strong> · {width} × {height} px · {colors} {colors === 1 ? 'color' : 'colors'}
      </p>
      <p>
        {change}{' '}
        {removed && (
          <>
            <span className="swatch" style={{ backgroundColor: removed }} /> {removed}
          </>
        )}
      </p>
    </>
  );
}

export function projectName(editor: WasmEditor) {
  return editor.name() || '(unnamed)';
}

export function exportStem(editor: WasmEditor, item: string) {
  const [first, ...others] = editor.images();
  if (item === first && !others.length) return fileStem(editor.name());
  const name = fileStem(editor.itemName(item), LONGEST_STEM / 2);
  return `${fileStem(editor.name(), LONGEST_STEM - 1 - Array.from(name).length)}-${name}`;
}

function fileStem(name: string, longest = LONGEST_STEM) {
  const stem =
    Array.from(name.slice(0, 2 * LONGEST_STEM))
      .slice(0, longest)
      .join('')
      .replace(/[\\/:*?"<>|\p{Cc}]/gu, '_')
      .trim()
      .replace(/[. ]+$/u, '') || DEFAULTS.name;
  return /^(con|prn|aux|nul|com[1-9]|lpt[1-9])(\.|$)/i.test(stem) ? '_' + stem : stem;
}

export function downloadBlob(blob: Blob, filename: string) {
  const link = document.createElement('a');
  link.download = filename;
  const url = URL.createObjectURL(blob);
  try {
    link.href = url;
    link.click();
  } finally {
    setTimeout(() => URL.revokeObjectURL(url), 0);
  }
}
