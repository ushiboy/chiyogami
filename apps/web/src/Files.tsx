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
  type RefObject,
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
  JSON: { label: 'Open project', accept: '.json,application/json', check: WasmEditor.checkJsonSize },
  PNG: { label: 'Import PNG', accept: '.png,image/png', check: WasmEditor.checkPngSize },
} as const;
const TITLES = { import: FORMATS.PNG.label, rename: 'Rename project', replace: 'Replace project' };
const IMPORT_PICTURE = { width: 446, height: 192 };
type Format = keyof typeof FORMATS;
type Imported = { kind: 'import'; png: WasmEditor; change: string; removed: string | undefined };
type Renaming = { kind: 'rename'; projectId: string };
type Replacement = { kind: 'replace'; name: string };
type SaveProps = Pick<Props, 'editor' | 'onError'>;
export interface FilesHandle {
  newProject: (opener: HTMLButtonElement | null) => void;
  openJson: (opener: HTMLButtonElement | null) => void;
  renameProject: (opener: HTMLButtonElement | null) => void;
}
export interface Props {
  actions: readonly ('new' | Format)[];
  ref?: Ref<FilesHandle>;
  replace: (next: WasmEditor, onlyIfEmpty?: boolean) => Promise<boolean>;
  editor?: WasmEditor;
  save: Autosave;
  onError: (message: string) => void;
}
export function Files({ actions, ref, editor, save, onError, replace }: Props) {
  const request = useRef(0);
  const cancel = useRef<HTMLButtonElement>(null);
  const dialog = useRef<HTMLDialogElement>(null);
  const opener = useRef<HTMLButtonElement | null>(null);
  const candidate = useRef<WasmEditor | null>(null);
  const jsonInput = useRef<HTMLInputElement>(null);
  const [mode, setMode] = useState<'new' | 'Reading JSON' | 'Reading PNG' | Imported | Renaming | Replacement>();
  const [issue, setIssue] = useState('');
  const { attempt, isBusy } = useAttempt(onError);
  const openDialog = useCallback(
    (nextMode: 'new' | Renaming, button: HTMLButtonElement | null) => {
      onError('');
      opener.current = button;
      setIssue('');
      setMode(nextMode);
      dialog.current?.showModal();
    },
    [onError],
  );
  useImperativeHandle(
    ref,
    () => ({
      newProject: (button) => openDialog('new', button),
      openJson: (button) => {
        onError('');
        opener.current = button;
        jsonInput.current?.click();
      },
      renameProject: (button) => {
        if (editor) openDialog({ kind: 'rename', projectId: editor.projectId() }, button);
      },
    }),
    [editor, onError, openDialog],
  );
  useLayoutEffect(() => {
    if (mode !== 'new' && (typeof mode !== 'object' || mode.kind !== 'rename')) cancel.current?.focus();
  }, [mode]);
  const drop = useCallback(() => {
    request.current++;
    candidate.current?.free();
    candidate.current = null;
  }, []);
  useLayoutEffect(() => drop, [drop]);
  function close() {
    drop();
    dialog.current?.close();
    setMode(undefined);
    setIssue('');
    opener.current?.focus();
  }
  function cancelUnlessBusy() {
    if (!isBusy.current) close();
  }
  async function open(file: File, format: Format) {
    const id = ++request.current;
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
        setMode({ kind: 'import', png, change, removed });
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
    if (typeof mode !== 'object' || mode.kind !== 'rename') return;
    const expectedId = mode.projectId;
    const name = String(new FormData(event.currentTarget).get('name'));
    void attempt(async () => {
      await save.change((project) => {
        if (project.projectId() !== expectedId) throw new Error('another project was saved in the place of this one');
        project.renameProject(name);
      });
      close();
    }, setIssue);
  }
  function confirmReplacing(next: WasmEditor) {
    candidate.current = next;
    setIssue('');
    setMode({ kind: 'replace', name: projectName(next) });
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
      if (id === request.current && save.hasProject) confirmReplacing(next);
      else {
        next.free();
        if (id === request.current) close();
      }
      return;
    }
    close();
  }
  return (
    <>
      {actions.map((action) =>
        action === 'new' ? (
          <button key={action} onClick={({ currentTarget }) => openDialog('new', currentTarget)}>
            New project
          </button>
        ) : (
          <FileButton
            key={action}
            format={action}
            inputRef={action === 'JSON' ? jsonInput : undefined}
            onStart={(button, choose) => {
              onError('');
              opener.current = button;
              choose();
            }}
            onFile={(file) => void open(file, action)}
          />
        ),
      )}
      {ref && !actions.includes('JSON') && (
        <input
          hidden
          type="file"
          aria-label="Project JSON"
          accept={FORMATS.JSON.accept}
          ref={jsonInput}
          onChange={(event) => {
            const file = event.currentTarget.files?.[0];
            event.currentTarget.value = '';
            if (file) void open(file, 'JSON');
          }}
        />
      )}
      <dialog
        ref={dialog}
        aria-label={typeof mode === 'object' ? TITLES[mode.kind] : mode === 'new' ? 'New project' : mode}
        onCancel={(event) => {
          event.preventDefault();
          cancelUnlessBusy();
        }}
      >
        {typeof mode === 'string' && mode !== 'new' && <p>{mode}…</p>}
        {mode === 'new' && (
          <form onSubmit={create}>
            <h2>New project</h2>
            <label>
              Name
              <input autoFocus name="name" defaultValue={DEFAULTS.name} />
            </label>
            <button type="submit">Create</button>
          </form>
        )}
        {typeof mode === 'object' && mode.kind === 'rename' && editor && (
          <form onSubmit={rename}>
            <h2>Rename project</h2>
            <label>
              Name
              <input autoFocus name="name" defaultValue={editor.name()} />
            </label>
            {issue && <p role="alert">{issue}</p>}
            <div className="dialog-actions">
              <button type="button" onClick={cancelUnlessBusy}>
                Cancel
              </button>
              <button>Rename</button>
            </div>
          </form>
        )}
        {typeof mode === 'object' && mode.kind === 'import' && (
          <>
            <h2>{TITLES.import}</h2>
            <PngPreview {...mode} onError={setIssue} />
            <p>Adding it keeps the other images as they are. It has its own palette.</p>
            <div className="dialog-actions">
              <button onClick={() => confirmReplacing(mode.png)}>Open as new project…</button>
              <button onClick={cancelUnlessBusy}>Cancel</button>
              <button autoFocus onClick={() => void attempt(() => handOver(add), setIssue)}>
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
            onConfirm={() => void attempt(() => handOver(replace), setIssue)}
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
          </Confirmation>
        )}
        {issue && (typeof mode !== 'object' || mode.kind !== 'rename') && <p role="alert">{issue}</p>}
        {typeof mode === 'string' && (
          <button ref={cancel} onClick={cancelUnlessBusy}>
            Cancel
          </button>
        )}
      </dialog>
    </>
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
      <SaveProject editor={editor} onError={setIssue} />
      <button onClick={onConfirm}>{action}</button>
      <button ref={cancel} onClick={onCancel}>
        Cancel
      </button>
      {issue && <p role="alert">{issue}</p>}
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

export function SaveProject({ editor, onError }: SaveProps) {
  return (
    <button disabled={!editor} onClick={() => editor && downloadProject(editor, onError)}>
      Download
    </button>
  );
}

interface FileButtonProps {
  format: Format;
  inputRef?: RefObject<HTMLInputElement | null>;
  onStart: (button: HTMLButtonElement, choose: () => void) => void;
  onFile: (file: File) => void;
}
function FileButton({ format, inputRef, onStart, onFile }: FileButtonProps) {
  const ownInput = useRef<HTMLInputElement>(null);
  const input = inputRef ?? ownInput;
  const { label, accept } = FORMATS[format];
  return (
    <>
      <button onClick={(event) => onStart(event.currentTarget, () => input.current?.click())}>{label}</button>
      <input
        hidden
        type="file"
        aria-label={`Project ${format}`}
        accept={accept}
        ref={input}
        onChange={(event) => {
          const file = event.currentTarget.files?.[0];
          event.currentTarget.value = '';
          if (file) onFile(file);
        }}
      />
    </>
  );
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
