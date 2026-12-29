import { useLayoutEffect, useRef } from 'react';

import type { Item, WasmEditor } from './editor/core';
import { Files, projectName, type Props as FilesProps } from './Files';
import { AddImage, AddMap, CARD_PICTURE, DeleteItem, RenameItem } from './ItemDialogs';
import { ItemList, summaryOf } from './ItemList';
import { TilesDialog } from './TilesDialog';

interface Props extends Omit<FilesProps, 'actions' | 'editor'> {
  editor: WasmEditor;
  items: Item[];
  onAdd: (item: Pick<Item, 'kind' | 'id'>) => void;
}
export function ImagesPage({ items, onAdd, ...files }: Props) {
  const { editor, save, onError } = files;
  const name = projectName(editor);
  const page = useRef<HTMLDivElement>(null);
  const deleted = useRef<{ id: string; index: number } | undefined>(undefined);
  useLayoutEffect(() => {
    if (!deleted.current || items.some(({ id }) => id === deleted.current?.id)) return;
    const links = page.current?.querySelectorAll('a');
    if (links && links.length > 0) links.item(Math.min(deleted.current.index, links.length - 1))?.focus();
    else page.current?.querySelector<HTMLButtonElement>('.bar button:last-of-type')?.focus();
    deleted.current = undefined;
  }, [items]);
  async function deleteItem(item: Item) {
    deleted.current = { id: item.id, index: items.indexOf(item) };
    try {
      await save.change((project) => project.deleteItem(item.id));
    } catch (error) {
      deleted.current = undefined;
      throw error;
    }
  }
  return (
    <div ref={page} className="images-page">
      <div className="bar">
        <h2 title={name}>{name}</h2>
        <span>{summaryOf(items)}</span>
        <Files actions={['PNG']} {...files} />
        <AddMap editor={editor} save={save} onError={onError} onAdd={onAdd} />
        <AddImage editor={editor} save={save} onError={onError} onAdd={onAdd} />
      </div>
      {items.length === 0 ? (
        <p className="m-0 py-12 text-center text-[#555c6e]">
          This project has no images yet. Add an image or import a PNG to start drawing.
        </p>
      ) : (
        <ItemList className="cards" items={items} picture={CARD_PICTURE} onError={onError}>
          {(item) => (
            <div role="group" aria-label={item.name}>
              <RenameItem item={item} save={save} onError={onError} />
              {item.kind === 'image' && <TilesDialog editor={editor} item={item} save={save} onError={onError} />}
              <DeleteItem editor={editor} item={item} onError={onError} onDelete={() => deleteItem(item)} />
            </div>
          )}
        </ItemList>
      )}
    </div>
  );
}
