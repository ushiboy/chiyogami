import { DialogButton, type Props as DialogProps } from './DialogButton';
import type { Band } from './editor/bands';
import type { WasmEditor } from './editor/core';
import { ItemForm } from './ItemDialogs';

interface Props extends Pick<DialogProps, 'title' | 'disabled' | 'onOpen'> {
  saveLabel: string;
  range?: Band;
  frame: number;
  editor: WasmEditor;
  image: string;
  frames: string[];
  onChange: (name: string) => void;
  onError: (message: string) => void;
}
export function RangeDialog({
  title,
  disabled,
  onOpen,
  saveLabel,
  range,
  frame,
  editor,
  image,
  frames,
  onChange,
  onError,
}: Props) {
  function save(form: FormData) {
    const name = String(form.get('name'));
    editor.setRange(range?.name, name, String(form.get('from')), String(form.get('to')));
    onChange(name);
  }
  const deletion = range && {
    action: 'Delete range',
    onDelete() {
      editor.deleteRange(image, range.name);
      onChange('');
    },
  };
  return (
    <DialogButton title={title} disabled={disabled} onOpen={onOpen}>
      {(close) => (
        <ItemForm title={title} action={saveLabel} onSubmit={save} deletion={deletion} close={close} onError={onError}>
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
        </ItemForm>
      )}
    </DialogButton>
  );
}
