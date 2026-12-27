import { useRef, useState, useLayoutEffect, type FormEvent } from 'react';

import { WasmEditor } from './editor/core';
import { messageOf } from './messageOf';
import { PictureCanvas } from './PictureCanvas';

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
const FORMATS = {
  JSON: { label: 'Open project', accept: '.json,application/json', check: WasmEditor.checkJsonSize },
  PNG: { label: 'Import PNG', accept: '.png,image/png', check: WasmEditor.checkPngSize },
} as const;
type Format = keyof typeof FORMATS;
type Preview = { editor: WasmEditor; change: string; removed: string | undefined };
type Replacement = { name: string; opensImage: boolean; png?: Preview };
type SaveProps = Pick<Props, 'editor' | 'onError'>;
export interface Props {
  actions: readonly ('new' | Format)[];
  replace: (next: WasmEditor, opensImage: boolean) => void;
  editor: WasmEditor;
  onError: (message: string) => void;
}
export function Files({ actions, editor, onError, replace }: Props) {
  const request = useRef(0);
  const nameInput = useRef<HTMLInputElement>(null);
  const cancel = useRef<HTMLButtonElement>(null);
  const dialog = useRef<HTMLDialogElement>(null);
  const opener = useRef<HTMLButtonElement | null>(null);
  const candidate = useRef<WasmEditor | null>(null);
  const [mode, setMode] = useState<'new' | Replacement | 'Reading JSON' | 'Reading PNG'>();
  const [issue, setIssue] = useState('');
  useLayoutEffect(() => {
    if (mode === 'new') nameInput.current?.focus();
    else if (mode) cancel.current?.focus();
  }, [mode]);
  useLayoutEffect(
    () => () => {
      request.current++;
      candidate.current?.free();
      candidate.current = null;
    },
    [],
  );
  function close(accepted?: Replacement) {
    request.current++;
    const next = candidate.current;
    candidate.current = null;
    if (next) {
      if (accepted) replace(next, accepted.opensImage);
      else next.free();
    }
    dialog.current?.close();
    setMode(undefined);
    setIssue('');
    opener.current?.focus();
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
        candidate.current = result.intoEditor();
        setMode({
          name: projectName(candidate.current),
          opensImage: false,
          png: { editor: candidate.current, change, removed },
        });
      } else {
        candidate.current = WasmEditor.openJson(data);
        setMode({ name: projectName(candidate.current), opensImage: false });
      }
    } catch (error) {
      if (id !== request.current) return;
      close();
      onError(messageOf(error));
    }
  }
  function create(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const data = new FormData(event.currentTarget);
    try {
      const colors = Uint8Array.fromHex(String(data.get('palette')).replaceAll(/\s/g, ''));
      candidate.current = new WasmEditor(
        String(data.get('name')),
        Number(data.get('width')),
        Number(data.get('height')),
        colors,
      );
      setIssue('');
      setMode({ name: projectName(candidate.current), opensImage: true });
    } catch (error) {
      setIssue(messageOf(error));
    }
  }
  function start(button: HTMLButtonElement) {
    opener.current = button;
    onError('');
  }
  return (
    <>
      {actions.map((action) =>
        action === 'new' ? (
          <button
            key={action}
            onClick={(event) => {
              start(event.currentTarget);
              setMode('new');
              dialog.current?.showModal();
            }}
          >
            New project
          </button>
        ) : (
          <FileButton key={action} format={action} onStart={start} onFile={(file) => void open(file, action)} />
        ),
      )}
      <dialog
        ref={dialog}
        aria-label={typeof mode === 'object' ? 'Replace project' : mode === 'new' ? 'New project' : mode}
        onCancel={(event) => {
          event.preventDefault();
          close();
        }}
      >
        {typeof mode === 'string' && mode !== 'new' && <p>{mode}…</p>}
        {mode === 'new' && (
          <form onSubmit={create}>
            <h2>New project</h2>
            <label>
              Name
              <input ref={nameInput} name="name" defaultValue={DEFAULTS.name} />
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
              <textarea name="palette" defaultValue={COLORS.join(' ')} />
            </label>
            <button type="submit">Create</button>
          </form>
        )}
        {typeof mode === 'object' && (
          <>
            <h2>Replace current project?</h2>
            <dl>
              <dt>Current project</dt>
              <dd dir="auto">{projectName(editor)}</dd>
              <dt>New project</dt>
              <dd dir="auto">{mode.name}</dd>
            </dl>
            {mode.png && <PngPreview {...mode.png} onError={setIssue} />}
            <p>
              Replacing the current project can’t be undone. Save project downloads the current project without
              replacing it.
            </p>
            <SaveProject editor={editor} onError={setIssue} />
            <button onClick={() => close(mode)}>Replace</button>
          </>
        )}
        {issue && <p role="alert">{issue}</p>}
        <button ref={cancel} onClick={() => close()}>
          Cancel
        </button>
      </dialog>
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
  onStart: (button: HTMLButtonElement) => void;
  onFile: (file: File) => void;
}
function FileButton({ format, onStart, onFile }: FileButtonProps) {
  const input = useRef<HTMLInputElement>(null);
  const { label, accept } = FORMATS[format];
  return (
    <>
      <button
        onClick={(event) => {
          onStart(event.currentTarget);
          input.current?.click();
        }}
      >
        {label}
      </button>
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

function PngPreview({ editor, change, removed, onError }: Preview & Pick<Props, 'onError'>) {
  const [image] = editor.images(),
    width = editor.width(image),
    height = editor.height(image),
    colors = editor.colors(image).length / 4;
  return (
    <>
      <PictureCanvas
        label="PNG preview"
        width={width}
        height={height}
        pixels={() => editor.frameRgba(image, 0)}
        onError={onError}
      />
      <p>
        {width} × {height} · {colors} {colors === 1 ? 'color' : 'colors'}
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

export function fileStem(name: string) {
  const stem =
    Array.from(name.slice(0, 122))
      .slice(0, 60)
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
