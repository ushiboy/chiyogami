import { type FormEvent, type ReactNode, useState } from 'react';

import { DialogButton } from './DialogButton';
import type { Autosave } from './editor/autosave';
import { hexColors, type Item, listImages, type WasmEditor } from './editor/core';
import { Confirmation, DEFAULTS, ImageFields, imageFields } from './Files';
import { PictureCanvas } from './PictureCanvas';
import { useAttempt } from './useAttempt';

export const CARD_PICTURE = { width: 168, height: 128 };
const KINDS = {
  image: { preview: 'Image preview', loss: 'Its layers, frames, ranges and palette go with it. Deleting an image' },
  map: { preview: 'Map preview', loss: 'Its layers go with it. Deleting a map' },
};

export interface Props {
  editor: WasmEditor;
  item: Item;
  save: Autosave;
  onError: (message: string) => void;
}
interface AddProps extends Omit<Props, 'item'> {
  onAdd: (item: Pick<Item, 'kind' | 'id'>) => void;
}
export function AddImage({ editor, save, onError, onAdd }: AddProps) {
  const images = listImages(editor);
  const [first] = images;
  async function add(form: FormData) {
    const fields = imageFields(form);
    let id = '';
    await save.change((project) => {
      project.addImage(...fields);
      [id] = project.images().slice(-1);
    });
    onAdd({ kind: 'image', id });
  }
  return (
    <DialogButton title="Add image" onOpen={clearing(onError)}>
      {(close) => (
        <ItemForm title="Add image" action="Add image" onSubmit={add} close={close} onError={onError}>
          <ImageFields name={`Image ${images.length + 1}`} colors={hexColors(editor, first.id)} />
          <p>Starts with the colors of {first.name}, the first image. Each image keeps its own palette.</p>
        </ItemForm>
      )}
    </DialogButton>
  );
}

export function AddMap({ editor, save, onError, onAdd }: AddProps) {
  const sizes = new Map(
    editor
      .images()
      .map((id) => editor.tiles(id))
      .filter((tiles) => tiles.length > 0)
      .map(([, width, height]) => [`${width} × ${height} px`, [width, height] as const]),
  );
  function openWithTiles(open: () => void) {
    onError(sizes.size ? '' : 'No image is used as tiles yet. Choose Tiles… on an image first');
    if (sizes.size) open();
  }
  async function add(form: FormData) {
    const size = sizes.get(String(form.get('tile')));
    if (!size) return;
    const [columns, rows] = [Number(form.get('width')), Number(form.get('height'))];
    let id = '';
    await save.change((project) => {
      project.addMap(String(form.get('name')), columns, rows, ...size);
      [id] = project.maps().slice(-1);
    });
    onAdd({ kind: 'map', id });
  }
  return (
    <DialogButton title="Add map" onOpen={openWithTiles}>
      {(close) => (
        <ItemForm title="Add map" action="Add map" onSubmit={add} close={close} onError={onError}>
          <label>
            Name
            <input autoFocus name="name" defaultValue={`Map ${editor.maps().length + 1}`} />
          </label>
          <div className="pair">
            <label>
              Width in tiles
              <input name="width" type="number" step="any" defaultValue={DEFAULTS.width} />
            </label>
            <label>
              Height in tiles
              <input name="height" type="number" step="any" defaultValue={DEFAULTS.height} />
            </label>
          </div>
          <label>
            Tile size
            <select name="tile">
              {[...sizes.keys()].map((size) => (
                <option key={size}>{size}</option>
              ))}
            </select>
          </label>
          <p>Takes the tiles of every image cut to this size.</p>
        </ItemForm>
      )}
    </DialogButton>
  );
}

export function RenameItem({ item, save, onError }: Omit<Props, 'editor'>) {
  const title = `Rename ${item.kind}`;
  function rename(form: FormData) {
    return save.change((project) => project.renameItem(item.id, String(form.get('name'))));
  }
  return (
    <DialogButton title={title} label="Rename" onOpen={clearing(onError)}>
      {(close) => (
        <ItemForm title={title} action="Rename" onSubmit={rename} close={close} onError={onError}>
          <label>
            Name
            <input autoFocus name="name" defaultValue={item.name} />
          </label>
        </ItemForm>
      )}
    </DialogButton>
  );
}

interface DeleteProps extends Omit<Props, 'save'> {
  onDelete: () => Promise<void>;
}
export function DeleteItem({ editor, item, onError, onDelete }: DeleteProps) {
  const { kind, id, name, width, height, facts, pixels } = item;
  const { preview, loss } = KINDS[kind];
  const [issue, setIssue] = useState('');
  const { attempt } = useAttempt(onError);
  function openIfDeletable(open: () => void) {
    void attempt(() => {
      editor.checkDeletion(id);
      setIssue('');
      open();
    }, onError);
  }
  return (
    <DialogButton title={`Delete ${kind}`} label="Delete" onOpen={openIfDeletable}>
      {(close) => (
        <Confirmation
          question={`Delete ${kind}?`}
          action="Delete"
          editor={editor}
          onConfirm={() =>
            void attempt(async () => {
              await onDelete();
              close();
            }, setIssue)
          }
          onCancel={close}
        >
          <PictureCanvas
            label={preview}
            width={width}
            height={height}
            box={CARD_PICTURE}
            pixels={pixels}
            onError={setIssue}
          />
          {issue && <p role="alert">{issue}</p>}
          <p className="facts">
            <strong>{name}</strong> · {facts}
          </p>
          <p>
            {loss} can’t be undone. Save project downloads the project as it is now, with this {kind}.
          </p>
        </Confirmation>
      )}
    </DialogButton>
  );
}

interface FormProps {
  title: string;
  action: string;
  disabled?: boolean;
  onSubmit: (form: FormData) => Promise<void>;
  close: () => void;
  onError: (message: string) => void;
  children: ReactNode;
}
export function ItemForm({ title, action, disabled, onSubmit, close, onError, children }: FormProps) {
  const [issue, setIssue] = useState('');
  const { attempt } = useAttempt(onError);
  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = new FormData(event.currentTarget);
    void attempt(async () => {
      await onSubmit(form);
      close();
    }, setIssue);
  }
  return (
    <form onSubmit={submit}>
      <h2>{title}</h2>
      {children}
      {issue && <p role="alert">{issue}</p>}
      <div className="dialog-actions">
        <button type="button" onClick={close}>
          Cancel
        </button>
        <button disabled={disabled}>{action}</button>
      </div>
    </form>
  );
}

export function clearing(onError: (message: string) => void) {
  return (open: () => void) => {
    onError('');
    open();
  };
}
