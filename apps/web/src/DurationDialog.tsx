import { useState } from 'react';

import { Dialog } from './DialogButton';
import { type Band, frameLabel } from './editor/bands';
import type { WasmEditor } from './editor/core';
import { ItemForm } from './ItemDialogs';

const TARGETS = ['All frames', 'Range', 'Frame'] as const;

interface Props {
  frame: number;
  durationsMs: Uint32Array;
  bands: Band[];
  chosenBand?: Band;
  editor: WasmEditor;
  frames: string[];
  close: () => void;
  onChange: () => void;
  onError: (message: string) => void;
}
export function DurationDialog(props: Props) {
  const { frame, durationsMs, bands, chosenBand, editor, frames, close, onChange, onError } = props;
  const [target, setTarget] = useState<(typeof TARGETS)[number]>('Frame');
  const spans = {
    'All frames': [{ label: '', first: 0, last: frames.length - 1 }],
    Range: bands,
    Frame: frames.map((_, index) => ({ label: frameLabel(index, durationsMs), first: index, last: index })),
  };
  const initialSpan = { Range: chosenBand && bands.indexOf(chosenBand), Frame: frame };
  function save(form: FormData) {
    const { first, last } = spans[target][Number(form.get('span'))];
    editor.setDuration(frames[first], frames[last], Number(form.get('duration')));
    onChange();
  }
  return (
    <Dialog title="Edit duration" close={close}>
      <ItemForm title="Edit duration" action="Save changes" onSubmit={save} close={close} onError={onError}>
        <label>
          Duration (ms)
          <input autoFocus type="number" step="any" name="duration" defaultValue={durationsMs[frame]} />
        </label>
        <fieldset className="mb-3">
          <legend>Apply to</legend>
          {TARGETS.map((name) => (
            <div key={name} className="flex min-h-9 items-center gap-2">
              <label className="check mb-0 w-24 shrink-0">
                <input
                  type="radio"
                  name="target"
                  value={name}
                  checked={name === target}
                  disabled={!spans[name].length}
                  onChange={() => setTarget(name)}
                />
                {name}
              </label>
              {name !== 'All frames' && (
                <select
                  aria-label={name}
                  name="span"
                  className="min-w-0 flex-1"
                  defaultValue={initialSpan[name]}
                  disabled={name !== target}
                >
                  {spans[name].map(({ label }, index) => (
                    <option key={index} value={index}>
                      {label}
                    </option>
                  ))}
                  {!spans[name].length && <option>No ranges</option>}
                </select>
              )}
            </div>
          ))}
        </fieldset>
      </ItemForm>
    </Dialog>
  );
}
