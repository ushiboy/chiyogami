import { useEffect, useRef, useState, useLayoutEffect, type FormEvent, type ReactNode } from 'react';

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
const TITLES = { import: FORMATS.PNG.label, replace: 'Replace project' };
const IMPORT_PICTURE = { width: 446, height: 192 };
type Format = keyof typeof FORMATS;
type Imported = { kind: 'import'; png: WasmEditor; change: string; removed: string | undefined };
type Replacement = { kind: 'replace'; name: string; opensImage: boolean };
type SaveProps = Pick<Props, 'editor' | 'onError'>;
export interface Props {
  actions: readonly ('new' | Format)[];
  replace: (next: WasmEditor, opensImage: boolean) => Promise<void>;
  editor: WasmEditor;
  save: Autosave;
  onError: (message: string) => void;
}
export function Files({ actions, editor, save, onError, replace }: Props) {
  const request = useRef(0);
  const cancel = useRef<HTMLButtonElement>(null);
  const dialog = useRef<HTMLDialogElement>(null);
  const opener = useRef<HTMLButtonElement | null>(null);
  const candidate = useRef<WasmEditor | null>(null);
  const [mode, setMode] = useState<'new' | 'Reading JSON' | 'Reading PNG' | Imported | Replacement>();
  const [issue, setIssue] = useState('');
  const { attempt, isBusy } = useAttempt(onError);
  useLayoutEffect(() => {
    if (mode !== 'new') cancel.current?.focus();
  }, [mode]);
  useLayoutEffect(
    () => () => {
      request.current++;
      candidate.current?.free();
      candidate.current = null;
    },
    [],
  );
  function close() {
    request.current++;
    candidate.current?.free();
    candidate.current = null;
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
      } else confirmReplacing(WasmEditor.openJson(data), false);
    } catch (error) {
      if (id !== request.current) return;
      close();
      onError(messageOf(error));
    }
  }
  function create(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    try {
      confirmReplacing(new WasmEditor(...imageFields(new FormData(event.currentTarget))), true);
    } catch (error) {
      setIssue(messageOf(error));
    }
  }
  function confirmReplacing(next: WasmEditor, opensImage: boolean) {
    candidate.current = next;
    setIssue('');
    setMode({ kind: 'replace', name: projectName(next), opensImage });
  }
  async function add(png: WasmEditor) {
    await save.change((project) => project.addFirstImageOf(png));
    close();
  }
  async function replaceCurrent(opensImage: boolean) {
    const id = request.current;
    const next = candidate.current;
    if (!next) return;
    candidate.current = null;
    try {
      await replace(next, opensImage);
    } catch (error) {
      if (id === request.current) candidate.current = next;
      else next.free();
      throw error;
    }
    close();
  }
  async function startReplacing(button: HTMLButtonElement, proceed: () => void) {
    opener.current = button;
    await save.checkReplaceable();
    proceed();
  }
  return (
    <>
      {actions.map((action) =>
        action === 'new' ? (
          <button
            key={action}
            onClick={({ currentTarget }) =>
              void attempt(
                () =>
                  startReplacing(currentTarget, () => {
                    setMode('new');
                    dialog.current?.showModal();
                  }),
                onError,
              )
            }
          >
            New project
          </button>
        ) : (
          <FileButton
            key={action}
            format={action}
            onStart={(button, choose) =>
              void attempt(() => {
                if (action === 'JSON') return startReplacing(button, choose);
                opener.current = button;
                choose();
              }, onError)
            }
            onFile={(file) => void open(file, action)}
          />
        ),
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
            <ImageFields name={DEFAULTS.name} colors={DEFAULTS.colors} />
            <button type="submit">Create</button>
          </form>
        )}
        {typeof mode === 'object' && mode.kind === 'import' && (
          <>
            <h2>{TITLES.import}</h2>
            <PngPreview {...mode} onError={setIssue} />
            <p>Adding it keeps the other images as they are. It has its own palette.</p>
            <div className="dialog-actions">
              <button
                onClick={() =>
                  void attempt(async () => {
                    await save.checkReplaceable();
                    confirmReplacing(mode.png, false);
                  }, setIssue)
                }
              >
                Open as new project…
              </button>
              <button onClick={cancelUnlessBusy}>Cancel</button>
              <button autoFocus onClick={() => void attempt(() => add(mode.png), setIssue)}>
                Add to this project
              </button>
            </div>
          </>
        )}
        {typeof mode === 'object' && mode.kind === 'replace' && (
          <Confirmation
            question="Replace current project?"
            action="Replace"
            editor={editor}
            onConfirm={() => void attempt(() => replaceCurrent(mode.opensImage), setIssue)}
            onCancel={cancelUnlessBusy}
          >
            <dl>
              <dt>Current project</dt>
              <dd dir="auto">{projectName(editor)}</dd>
              <dt>New project</dt>
              <dd dir="auto">{mode.name}</dd>
            </dl>
            <p>
              Replacing the current project can’t be undone. Save project downloads the current project without
              replacing it.
            </p>
          </Confirmation>
        )}
        {issue && <p role="alert">{issue}</p>}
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

export function imageFields(form: FormData): ConstructorParameters<typeof WasmEditor> {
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

export function SaveProject({ editor, onError }: SaveProps) {
  function save() {
    try {
      const blob = new Blob([new Uint8Array(editor.json())], { type: 'application/json' });
      downloadBlob(blob, fileStem(editor.name()) + '.chiyogami.json');
      onError('');
    } catch (error) {
      onError(messageOf(error));
    }
  }
  return <button onClick={save}>Save project</button>;
}

interface FileButtonProps {
  format: Format;
  onStart: (button: HTMLButtonElement, choose: () => void) => void;
  onFile: (file: File) => void;
}
function FileButton({ format, onStart, onFile }: FileButtonProps) {
  const input = useRef<HTMLInputElement>(null);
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

export function exportStem(editor: WasmEditor, image: string) {
  if (editor.images().length === 1) return fileStem(editor.name());
  const name = fileStem(editor.imageName(image), LONGEST_STEM / 2);
  return `${fileStem(editor.name(), LONGEST_STEM - 1 - name.length)}-${name}`;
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
