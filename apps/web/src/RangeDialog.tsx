import { type FormEvent, useState } from 'react';

import { DialogButton, type Props as DialogProps } from './DialogButton';
import type { Band } from './editor/bands';
import type { WasmEditor } from './editor/core';
import { messageOf } from './messageOf';

interface FormProps {
  title: string;
  saveLabel: string;
  range?: Band;
  frame: number;
  editor: WasmEditor;
  image: string;
  frames: string[];
  onChange: (name: string) => void;
}
type Props = FormProps & Omit<DialogProps, 'children'>;
export function RangeDialog({ disabled, onOpen, ...form }: Props) {
  return (
    <DialogButton title={form.title} disabled={disabled} onOpen={onOpen}>
      {(close) => <RangeForm {...form} close={close} />}
    </DialogButton>
  );
}

function RangeForm({
  title,
  saveLabel,
  range,
  frame,
  editor,
  image,
  frames,
  onChange,
  close,
}: FormProps & { close: () => void }) {
  const [issue, setIssue] = useState('');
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
      <div className="dialog-actions">
        {range && (
          <button type="button" onClick={() => attempt(() => editor.deleteRange(image, range.name), '')}>
            Delete range
          </button>
        )}
        <button type="button" onClick={close}>
          Cancel
        </button>
        <button>{saveLabel}</button>
      </div>
    </form>
  );
}
