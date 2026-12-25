import { useRef, useState, useLayoutEffect, type RefObject, type FormEvent } from 'react';

import { messageOf } from './bridge/connectBridge';
import { WasmEditor } from './editor/core';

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
interface Props {
  replace: (next: WasmEditor) => void;
  editor: WasmEditor;
  prepare: RefObject<(() => boolean) | null>;
  onError: (message: string) => void;
}
export function Files({ editor, prepare, onError, replace }: Props) {
  const name = editor.name();
  const input = useRef<HTMLInputElement>(null);
  const request = useRef(0);
  const nameInput = useRef<HTMLInputElement>(null);
  const cancel = useRef<HTMLButtonElement>(null);
  const dialog = useRef<HTMLDialogElement>(null);
  const opener = useRef<HTMLButtonElement | null>(null);
  const candidate = useRef<WasmEditor | null>(null);
  const [mode, setMode] = useState<'new' | { name: string } | 'reading'>();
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
  function close(accept = false) {
    request.current++;
    const next = candidate.current;
    candidate.current = null;
    if (next) {
      if (accept) replace(next);
      else next.free();
    }
    dialog.current?.close();
    setMode(undefined);
    setIssue('');
    opener.current?.focus();
  }
  async function open(file: File) {
    const id = ++request.current;
    try {
      WasmEditor.checkJsonSize(file.size);
      setMode('reading');
      dialog.current?.showModal();
      const bytes = await file.arrayBuffer();
      if (id !== request.current) return;
      candidate.current = WasmEditor.openJson(new Uint8Array(bytes));
      setMode({ name: candidate.current.name() });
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
      setMode({ name: candidate.current.name() });
    } catch (error) {
      setIssue(messageOf(error));
    }
  }
  function download(format: 'json' | 'png') {
    if (!prepare.current?.()) return;
    try {
      const bytes = editor[format]();
      const blob = new Blob([new Uint8Array(bytes)], { type: format === 'json' ? 'application/json' : 'image/png' });
      downloadBlob(blob, fileStem(name) + (format === 'json' ? '.chiyogami.json' : '.png'));
      onError('');
    } catch (error) {
      onError(messageOf(error));
    }
  }
  return (
    <>
      <button
        onClick={(event) => {
          if (!prepare.current?.()) return;
          opener.current = event.currentTarget;
          setMode('new');
          onError('');
          dialog.current?.showModal();
        }}
      >
        New
      </button>
      <button
        onClick={(event) => {
          if (!prepare.current?.()) return;
          opener.current = event.currentTarget;
          onError('');
          input.current?.click();
        }}
      >
        Open JSON
      </button>
      <input
        hidden
        type="file"
        aria-label="Project JSON"
        accept=".json,application/json"
        ref={input}
        onChange={(event) => {
          const file = event.currentTarget.files?.[0];
          event.currentTarget.value = '';
          if (file) void open(file);
        }}
      />
      <dialog
        ref={dialog}
        aria-label={mode === 'reading' ? 'Reading JSON' : typeof mode === 'object' ? 'Replace project' : 'New project'}
        onCancel={(event) => {
          event.preventDefault();
          close();
        }}
      >
        {mode === 'reading' && <p>Reading JSON…</p>}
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
              <dd dir="auto">{name || '(unnamed)'}</dd>
              <dt>New project</dt>
              <dd dir="auto">{mode.name || '(unnamed)'}</dd>
            </dl>
            <p>
              Replacing the current project can’t be undone. Download JSON saves the current project without replacing
              it.
            </p>
            <button onClick={() => download('json')}>Download JSON</button>
            <button onClick={() => close(true)}>Replace</button>
          </>
        )}
        {issue && <p role="alert">{issue}</p>}
        <button ref={cancel} onClick={() => close()}>
          Cancel
        </button>
      </dialog>
      <button onClick={() => download('json')}>Download JSON</button>
      <button onClick={() => download('png')}>Export PNG</button>
      <strong title={name}>{name}</strong>
    </>
  );
}

function fileStem(name: string) {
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
