import { useLayoutEffect, useRef, type ReactNode } from 'react';

import type { Layer, WasmEditor } from './editor/core';
import { reveal } from './reveal';

export type LayerAction = 'add' | 'delete' | 'up' | 'down' | 'visibility' | 'lock' | 'rename';

interface Props {
  layers: Layer[];
  layer: number;
  note?: ReactNode;
  disabled: boolean;
  onSelect: (index: number) => void;
  onChange: (action: LayerAction, index?: number, name?: string) => void;
}
export function Layers({ layers, layer, note, disabled, onSelect, onChange }: Props) {
  const selected = layers[layer];
  const list = useRef<HTMLDivElement>(null);
  useLayoutEffect(
    () => reveal(list.current, list.current?.children[layers.length - 1 - layer]),
    [layer, layers.length],
  );
  const nameInput = useRef<HTMLInputElement>(null);
  useLayoutEffect(() => {
    if (nameInput.current) nameInput.current.value = selected.name;
  }, [selected.name]);
  function rename() {
    onChange('rename', layer, nameInput.current?.value);
  }
  return (
    <fieldset disabled={disabled}>
      <legend>
        Layers
        {note}
      </legend>
      <div className="layers" ref={list}>
        {layers
          .map((entry, index) => (
            <div key={entry.id}>
              <button aria-pressed={layer === index} onClick={() => onSelect(index)} title={entry.name}>
                {entry.name}
              </button>
              <button
                aria-label={`Visible — ${entry.name}`}
                title={entry.visible ? 'Hide' : 'Show'}
                aria-pressed={entry.visible}
                onClick={() => onChange('visibility', index)}
              >
                <svg aria-hidden="true" viewBox="0 0 24 24">
                  <path d="M2 12Q12 -3 22 12Q12 27 2 12Z" />
                  {entry.visible ? <circle cx="12" cy="12" r="3" /> : <path d="M3 3L21 21" />}
                </svg>
              </button>
              <button
                aria-label={`Locked — ${entry.name}`}
                title={entry.locked ? 'Unlock' : 'Lock'}
                aria-pressed={entry.locked}
                onClick={() => onChange('lock', index)}
              >
                <svg aria-hidden="true" viewBox="0 0 24 24">
                  <rect x="5" y="10" width="14" height="11" rx="2" />
                  <path d={entry.locked ? 'M8 10V7a4 4 0 0 1 8 0V10' : 'M8 10V7a4 4 0 0 1 8 0'} />
                </svg>
              </button>
            </div>
          ))
          .toReversed()}
      </div>
      <label>
        Layer name
        <input
          key={selected.id}
          defaultValue={selected.name}
          ref={nameInput}
          onKeyDown={(event) => {
            if (event.key === 'Enter' && !event.nativeEvent.isComposing && event.keyCode !== 229) rename();
          }}
        />
      </label>
      <button onClick={rename}>Rename</button>
      <button disabled={layer === layers.length - 1} onClick={() => onChange('up')}>
        Move up
      </button>
      <button disabled={layer === 0} onClick={() => onChange('down')}>
        Move down
      </button>
      <button onClick={() => onChange('add')}>Add layer</button>
      <button onClick={() => onChange('delete')}>Delete layer</button>
    </fieldset>
  );
}

export function changeLayer(editor: WasmEditor, item: string, action: LayerAction, index: number, name: string) {
  if (action === 'rename') editor.rename(item, index, name);
  else editor.layer(item, index, action);
}

export function layerAfter(action: string, layer: number, layers: Layer[], next: Layer[]) {
  if (action === 'add') return layer + 1;
  const retained = next.findIndex(({ id }) => id === layers[layer].id);
  return retained < 0 ? Math.max(0, layer - 1) : retained;
}
