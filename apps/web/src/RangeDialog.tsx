import { type FormEvent, useRef, useState } from 'react';

import type { Band } from './editor/bands';
import type { WasmEditor } from './editor/core';
import { messageOf } from './messageOf';

interface Props {
  title: string;
  saveLabel: string;
  range?: Band;
  frame: number;
  disabled: boolean;
  editor: WasmEditor;
  frames: string[];
  onChange: (name: string) => void;
  onOpen: (open: () => void) => void;
}
export function RangeDialog({ title, saveLabel, range, frame, disabled, editor, frames, onChange, onOpen }: Props) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [isOpen, setOpen] = useState(false);
  const [issue, setIssue] = useState('');
  function close() {
    dialog.current?.close();
    setOpen(false);
  }
  function attempt(edit: () => void, name: string) {
    try {
      edit();
      close();
      onChange(name);
    } catch (error) {
      setIssue(messageOf(error));
    }
  }
  function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const data = new FormData(event.currentTarget);
    const name = String(data.get('name'));
    attempt(() => editor.setRange(range?.name, name, String(data.get('from')), String(data.get('to'))), name);
  }
  return (
    <>
      <button
        disabled={disabled}
        onClick={() =>
          onOpen(() => {
            setIssue('');
            setOpen(true);
            dialog.current?.showModal();
          })
        }
      >
        {title}…
      </button>
      <dialog
        ref={dialog}
        className="range"
        aria-label={title}
        onCancel={(event) => {
          event.preventDefault();
          close();
        }}
      >
        {isOpen && (
          <form onSubmit={save}>
            <h2>{title}</h2>
            <div className="range-fields">
              <label>
                Name
                <input name="name" autoFocus defaultValue={range?.name} />
              </label>
              {(
                [
                  ['From', 'from', range?.first],
                  ['Through', 'to', range?.last],
                ] as const
              ).map(([label, field, index]) => (
                <label key={field}>
                  {label}
                  <select name={field} defaultValue={frames[index ?? frame]}>
                    {frames.map((id, position) => (
                      <option key={id} value={id}>
                        {position + 1}
                      </option>
                    ))}
                  </select>
                </label>
              ))}
            </div>
            <p>Both endpoints are included. Loops forward.</p>
            {issue && <p role="alert">{issue}</p>}
            <div className="range-actions">
              {range && (
                <button type="button" onClick={() => attempt(() => editor.deleteRange(range.name), '')}>
                  Delete range
                </button>
              )}
              <button type="button" onClick={close}>
                Cancel
              </button>
              <button>{saveLabel}</button>
            </div>
          </form>
        )}
      </dialog>
    </>
  );
}
