import { type FormEvent, useRef, useState } from 'react';

import type { Band } from './editor/bands';
import type { WasmEditor } from './editor/core';
import { messageOf } from './messageOf';

interface Props {
  bands: Band[];
  chosen: string;
  disabled: boolean;
  editor: WasmEditor;
  frames: string[];
  onChange: (previousName: string | undefined, name: string) => void;
  onOpen: (open: () => void) => void;
}
export function RangesDialog({ bands, chosen, disabled, editor, frames, onChange, onOpen }: Props) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [target, setTarget] = useState<string>();
  const [issue, setIssue] = useState('');
  const band = bands.find(({ name }) => name === target);
  function choose(name: string) {
    setIssue('');
    setTarget(name);
  }
  function close() {
    dialog.current?.close();
    setTarget(undefined);
  }
  function attempt(edit: () => string) {
    try {
      const name = edit();
      close();
      onChange(band?.name, name);
    } catch (error) {
      setIssue(messageOf(error));
    }
  }
  function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const data = new FormData(event.currentTarget);
    const name = String(data.get('name'));
    attempt(() => {
      editor.setRange(band?.name, name, String(data.get('from')), String(data.get('to')));
      return name;
    });
  }
  return (
    <>
      <button
        disabled={disabled}
        onClick={() =>
          onOpen(() => {
            choose(chosen || (bands[0]?.name ?? ''));
            dialog.current?.showModal();
          })
        }
      >
        Edit ranges…
      </button>
      <dialog
        ref={dialog}
        className="ranges"
        aria-label="Animation ranges"
        onCancel={(event) => {
          event.preventDefault();
          close();
        }}
      >
        {target !== undefined && (
          <>
            <h2>Animation ranges</h2>
            <div className="range-list">
              {bands.map(({ name, label }) => (
                <button key={name} aria-pressed={name === target} title={label} onClick={() => choose(name)}>
                  {label}
                </button>
              ))}
            </div>
            <button aria-pressed={!band} onClick={() => choose('')}>
              + Add range
            </button>
            <form key={target} onSubmit={save}>
              <div className="range-fields">
                <label>
                  Name
                  <input name="name" autoFocus defaultValue={band?.name} />
                </label>
                {(
                  [
                    ['From', 'from', band?.first],
                    ['Through', 'to', band?.last],
                  ] as const
                ).map(([label, field, index]) => (
                  <label key={field}>
                    {label}
                    <select name={field} defaultValue={frames[index ?? 0]}>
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
                {band && (
                  <button
                    type="button"
                    onClick={() =>
                      attempt(() => {
                        editor.deleteRange(band.name);
                        return '';
                      })
                    }
                  >
                    Delete range
                  </button>
                )}
                <button type="button" onClick={close}>
                  Cancel
                </button>
                <button>Save changes</button>
              </div>
            </form>
          </>
        )}
      </dialog>
    </>
  );
}
