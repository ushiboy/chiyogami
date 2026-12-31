import { useLayoutEffect, useRef, type ReactNode } from 'react';
import { LuArrowDown, LuArrowUp, LuEye, LuEyeOff, LuLock, LuLockOpen, LuPencil, LuPlus } from 'react-icons/lu';

import { DialogButton, type Props as DialogProps } from './DialogButton';
import type { Layer, WasmEditor } from './editor/core';
import { followId } from './editor/followId';
import { IconButton } from './IconButton';
import { ItemForm } from './ItemDialogs';
import { reveal } from './reveal';
import { useFocusAfterDeletion } from './useFocusAfterDeletion';

export type LayerAction = 'add' | 'delete' | 'up' | 'down' | 'visibility' | 'lock' | 'rename';

interface Props extends Pick<DialogProps, 'onOpen'> {
  layers: Layer[];
  layer: number;
  legend: ReactNode;
  disabled: boolean;
  onSelect: (index: number) => void;
  onChange: (action: LayerAction, index?: number) => void;
  onEdit: (action: LayerAction, index: number, name?: string) => void;
  onError: (message: string) => void;
}
export function Layers({ layers, layer, legend, disabled, onOpen, onSelect, onChange, onEdit, onError }: Props) {
  const list = useRef<HTMLDivElement>(null);
  useLayoutEffect(
    () => reveal(list.current, list.current?.children[layers.length - 1 - layer]),
    [layer, layers.length],
  );
  const focusAfterDeletion = useFocusAfterDeletion(() =>
    list.current?.children[layers.length - 1 - layer].querySelector('button'),
  );
  const editing = 'Edit layer';
  return (
    <fieldset disabled={disabled} className="min-h-0 flex-initial">
      <legend>{legend}</legend>
      <div
        ref={list}
        className="flex min-h-0 flex-col gap-1.5 overflow-auto px-0.5 py-1 *:*:focus-visible:-outline-offset-3"
      >
        {layers
          .map((entry, index) => (
            <div key={entry.id} className="grid shrink-0 grid-cols-[minmax(0,1fr)_auto_auto_auto] items-center gap-px">
              <button
                aria-pressed={layer === index}
                className="truncate px-2 py-1.5 text-left"
                onClick={() => onSelect(index)}
                title={entry.name}
              >
                {entry.name}
              </button>
              <IconButton
                size="row"
                label={`Visible — ${entry.name}`}
                title={entry.visible ? 'Hide' : 'Show'}
                icon={entry.visible ? LuEye : LuEyeOff}
                isPressed={entry.visible}
                onClick={() => onChange('visibility', index)}
              />
              <IconButton
                size="row"
                label={`Locked — ${entry.name}`}
                title={entry.locked ? 'Unlock' : 'Lock'}
                icon={entry.locked ? LuLock : LuLockOpen}
                isPressed={entry.locked}
                onClick={() => onChange('lock', index)}
              />
              <DialogButton title={editing} label={`Edit — ${entry.name}`} icon={LuPencil} size="row" onOpen={onOpen}>
                {(close) => (
                  <ItemForm
                    title={editing}
                    action="Save changes"
                    onSubmit={(form) => onEdit('rename', index, String(form.get('name')))}
                    deletion={{
                      action: 'Delete layer',
                      onDelete(event) {
                        onEdit('delete', index);
                        focusAfterDeletion(event);
                      },
                    }}
                    close={close}
                    onError={onError}
                  >
                    <label>
                      Name
                      <input autoFocus name="name" defaultValue={entry.name} />
                    </label>
                  </ItemForm>
                )}
              </DialogButton>
            </div>
          ))
          .toReversed()}
      </div>
      <div className="flex shrink-0 justify-between">
        <IconButton label="Add layer" icon={LuPlus} onClick={() => onChange('add')} />
        <div className="flex">
          <IconButton
            label="Move up"
            icon={LuArrowUp}
            disabled={layer === layers.length - 1}
            onClick={() => onChange('up')}
          />
          <IconButton label="Move down" icon={LuArrowDown} disabled={layer === 0} onClick={() => onChange('down')} />
        </div>
      </div>
    </fieldset>
  );
}

export function changeLayer(editor: WasmEditor, item: string, action: LayerAction, index: number, name: string) {
  if (action === 'rename') editor.rename(item, index, name);
  else editor.layer(item, index, action);
}

export function layerAfter(action: string, layer: number, layers: Layer[], next: Layer[]) {
  if (action === 'add') return layer + 1;
  const [ids, nextIds] = [layers, next].map((list) => list.map(({ id }) => id));
  return followId(ids, layer, nextIds);
}
