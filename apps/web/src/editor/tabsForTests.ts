import { IDBObjectStore } from 'fake-indexeddb';
import { expect, vi } from 'vitest';

import { Autosave, type SaveState } from './autosave';
import { listImages, WasmEditor } from './core';

const PALETTE = new Uint8Array([0, 0, 0, 0]);

const cleanups: (() => void)[] = [];

export async function openTab() {
  const editors = new Set<WasmEditor>();
  const notices: string[] = [];
  let state: SaveState = { kind: 'clean' };
  let shown: WasmEditor | undefined;
  function show(next: WasmEditor) {
    shown = next;
    editors.add(next);
  }
  const save = new Autosave({
    onState: (next) => (state = next),
    onProject: show,
    onNotice: (notice) => notices.push(notice),
  });
  const first = (await save.restore()) ?? new WasmEditor('Untitled', 1, 1, PALETTE);
  show(first);
  save.attach(first);
  cleanups.push(() => {
    save.dispose();
    for (const each of editors) each.free();
  });
  const tab = {
    save,
    notices,
    get editor() {
      return shown ?? first;
    },
    get state() {
      return state;
    },
    get names() {
      return listImages(tab.editor).map(({ name }) => name);
    },
    open: (image: string, onWait = () => {}) => save.open(image, onWait),
    draw(image: string, x: number, color = 1) {
      tab.editor.begin(image, 0, 0, 'pencil', [x, 0], color);
      tab.editor.commit();
      save.changed(tab.editor.revision(), image);
    },
    async flushed() {
      window.dispatchEvent(new Event('pagehide'));
      await tab.settled('clean');
    },
    settled: (kind: SaveState['kind']) => vi.waitFor(() => expect(state.kind).toBe(kind)),
  };
  return tab;
}

export function closeTabs() {
  for (const clean of cleanups.splice(0)) clean();
}

export function failWrites() {
  return vi.spyOn(IDBObjectStore.prototype, 'put').mockImplementation(() => {
    throw new DOMException('Full storage', 'QuotaExceededError');
  });
}
