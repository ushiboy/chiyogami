import { LuPencil } from 'react-icons/lu';

import { DialogButton, type Props as DialogProps } from './DialogButton';
import type { Band } from './editor/bands';
import type { WasmEditor } from './editor/core';
import { ItemForm } from './ItemDialogs';

interface Props extends Pick<DialogProps, 'onOpen'> {
  frame: number;
  durationMs: number;
  range?: Band;
  editor: WasmEditor;
  frames: string[];
  onChange: () => void;
  onError: (message: string) => void;
}
export function FrameDialog({ frame, durationMs, range, editor, frames, onOpen, onChange, onError }: Props) {
  const title = `Edit frame ${frame + 1}`;
  const spans = [
    { label: 'This frame', first: frame, last: frame },
    ...(range ? [range] : []),
    { label: 'All frames', first: 0, last: frames.length - 1 },
  ];
  function save(form: FormData) {
    const { first, last } = spans[Number(form.get('span'))];
    editor.setDuration(frames[first], frames[last], Number(form.get('duration')));
    onChange();
  }
  return (
    <DialogButton title={title} label="Edit frame" icon={LuPencil} onOpen={onOpen}>
      {(close) => (
        <ItemForm title={title} action="Save changes" onSubmit={save} close={close} onError={onError}>
          <div className="pair">
            <label>
              Duration (ms)
              <input autoFocus type="number" step="any" name="duration" defaultValue={durationMs} />
            </label>
            <label>
              Apply to
              <select name="span">
                {spans.map(({ label }, index) => (
                  <option key={index} value={index}>
                    {label}
                  </option>
                ))}
              </select>
            </label>
          </div>
        </ItemForm>
      )}
    </DialogButton>
  );
}
