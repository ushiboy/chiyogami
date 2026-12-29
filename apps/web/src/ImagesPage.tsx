import { useLayoutEffect, useRef } from 'react';

import type { Autosave } from './editor/autosave';
import type { Asset, WasmEditor } from './editor/core';
import { projectName } from './Files';
import { CARD_PICTURE, DeleteItem, RenameItem } from './ItemDialogs';
import { ItemList, summaryOf } from './ItemList';
import { TilesDialog } from './TilesDialog';

interface Props {
  editor: WasmEditor;
  save: Autosave;
  items: Asset[];
  onAddImage: (opener: HTMLButtonElement | null) => void;
  onImportPng: (opener: HTMLButtonElement | null) => void;
  onError: (message: string) => void;
}
export function ImagesPage({ editor, save, items, onAddImage, onImportPng, onError }: Props) {
  const name = projectName(editor);
  const page = useRef<HTMLDivElement>(null);
  const deleted = useRef<{ id: string; index: number } | undefined>(undefined);
  useLayoutEffect(() => {
    if (!deleted.current || items.some(({ id }) => id === deleted.current?.id)) return;
    const links = page.current?.querySelectorAll('a');
    if (links && links.length > 0) links.item(Math.min(deleted.current.index, links.length - 1))?.focus();
    else page.current?.querySelector<HTMLButtonElement>('button')?.focus();
    deleted.current = undefined;
  }, [items]);
  async function deleteItem(item: Asset) {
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
      <div className="mb-5 flex items-center gap-2 whitespace-nowrap">
        <h2 className="m-0 overflow-hidden text-[22px] text-ellipsis" title={name}>
          {name}
        </h2>
        <span className="mr-auto text-small text-[#555a66]">{summaryOf(items)}</span>
      </div>
      {items.length === 0 ? (
        <div className="flex flex-col items-center justify-center gap-4 py-12 text-center">
          <p className="m-0 text-[#555c6e]">
            This project has no assets yet. Add an image or import a PNG to start drawing.
          </p>
          <div className="flex items-center gap-2">
            <button onClick={({ currentTarget }) => onAddImage(currentTarget)}>Add Image…</button>
            <button onClick={({ currentTarget }) => onImportPng(currentTarget)}>Import PNG…</button>
          </div>
        </div>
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
