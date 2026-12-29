import { Dialog } from './DialogButton';
import type { Band } from './editor/bands';
import type { WasmEditor } from './editor/core';
import { ItemForm } from './ItemDialogs';

interface Props {
  range?: Band;
  frame: number;
  editor: WasmEditor;
  image: string;
  frames: string[];
  close: () => void;
  onChange: (name: string) => void;
  onError: (message: string) => void;
}
export function RangeDialog({ range, frame, editor, image, frames, close, onChange, onError }: Props) {
  const [title, action] = range ? ['Edit range', 'Save changes'] : ['Add range', 'Add range'];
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
    <Dialog title={title} close={close}>
      <ItemForm title={title} action={action} onSubmit={save} deletion={deletion} close={close} onError={onError}>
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
    </Dialog>
  );
}
