import { useLayoutEffect, useRef, useState } from 'react';

import type { Autosave } from './editor/autosave';
import type { Asset, WasmEditor } from './editor/core';
import { projectName } from './Files';
import { CARD_PICTURE, DeleteItemDialog, RenameItemDialog } from './ItemDialogs';
import { ItemList, summaryOf } from './ItemList';
import { Menu } from './Menu';
import { messageOf } from './messageOf';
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
  const returnFocus = useRef<HTMLButtonElement | null>(null);
  const [dialog, setDialog] = useState<{
    kind: 'rename' | 'tiles' | 'delete';
    item: Asset;
    opener: HTMLButtonElement | null;
  }>();
  useLayoutEffect(() => {
    if (!deleted.current || items.some(({ id }) => id === deleted.current?.id)) return;
    const links = page.current?.querySelectorAll('a');
    if (links && links.length > 0) links.item(Math.min(deleted.current.index, links.length - 1))?.focus();
    else page.current?.querySelector<HTMLButtonElement>('button')?.focus();
    deleted.current = undefined;
  }, [items]);
  useLayoutEffect(() => {
    if (dialog || !returnFocus.current) return;
    const target = returnFocus.current;
    returnFocus.current = null;
    if (target.isConnected) target.focus();
  }, [dialog]);
  async function deleteItem(item: Asset) {
    deleted.current = { id: item.id, index: items.indexOf(item) };
    try {
      await save.change((project) => project.deleteItem(item.id));
    } catch (error) {
      deleted.current = undefined;
      throw error;
    }
  }
  function openDialog(kind: 'rename' | 'tiles', item: Asset, opener: HTMLButtonElement | null) {
    onError('');
    setDialog({ kind, item, opener });
  }
  function openDelete(item: Asset, opener: HTMLButtonElement | null) {
    try {
      editor.checkDeletion(item.id);
      onError('');
      setDialog({ kind: 'delete', item, opener });
    } catch (error) {
      onError(messageOf(error));
    }
  }
  function closeDialog() {
    returnFocus.current = deleted.current ? null : (dialog?.opener ?? null);
    setDialog(undefined);
  }
  const activeItem = dialog && items.find(({ id }) => id === dialog.item.id);
  if (dialog && !activeItem) setDialog(undefined);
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
        <ItemList
          className="cards m-0 grid list-none grid-cols-[repeat(auto-fill,minmax(248px,1fr))] gap-5 p-0 [&_a]:grid [&_a]:gap-0.5 [&_a]:rounded-lg [&_a>:is(strong,small)]:mx-3 [&>li]:rounded-lg [&>li]:border [&>li]:border-[#c9cbd1] [&>li]:bg-white"
          items={items}
          picture={CARD_PICTURE}
          onError={onError}
        >
          {(item) => (
            <div className="flex justify-end px-2 py-1.5">
              <Menu
                label={menuLabel(item, items)}
                groups={[
                  item.kind === 'image'
                    ? [
                        { label: 'Rename…', onChoose: (opener) => openDialog('rename', item, opener) },
                        { label: 'Tiles…', onChoose: (opener) => openDialog('tiles', item, opener) },
                      ]
                    : [{ label: 'Rename…', onChoose: (opener) => openDialog('rename', item, opener) }],
                  [{ label: 'Delete…', onChoose: (opener) => openDelete(item, opener) }],
                ]}
              />
            </div>
          )}
        </ItemList>
      )}
      {activeItem && dialog.kind === 'rename' && (
        <RenameItemDialog item={activeItem} save={save} onError={onError} close={closeDialog} />
      )}
      {activeItem && dialog.kind === 'tiles' && (
        <TilesDialog editor={editor} item={activeItem} save={save} onError={onError} close={closeDialog} />
      )}
      {activeItem && dialog.kind === 'delete' && (
        <DeleteItemDialog
          editor={editor}
          item={activeItem}
          onError={onError}
          onDelete={() => deleteItem(activeItem)}
          close={closeDialog}
        />
      )}
    </div>
  );
}

function menuLabel(item: Asset, items: Asset[]) {
  const sameName = items.filter((other) => other.name === item.name);
  if (sameName.length <= 1) return `${item.name} menu`;
  const sameKind = sameName.filter((other) => other.kind === item.kind);
  const qualifier = sameKind.length > 1 ? `${item.kind} ${sameKind.indexOf(item) + 1}` : item.kind;
  return `${item.name} (${qualifier}) menu`;
}
