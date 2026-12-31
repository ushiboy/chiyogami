import { IDBObjectStore } from 'fake-indexeddb';
import { expect, vi } from 'vitest';

import { Autosave, type SaveState } from './autosave';
import { listImages, type WasmEditor } from './core';
import { revisionOf, TREE } from './townForTests';

const cleanups: (() => void)[] = [];

export async function openTab() {
  const editors = new Set<WasmEditor>();
  let state: SaveState = { isDirty: false };
  let shown: WasmEditor | undefined;
  function show(next: WasmEditor) {
    shown = next;
    editors.add(next);
  }
  const save = new Autosave({
    onState: (next) => (state = next),
    onProject: show,
    onEdit: show,
  });
  const first = await save.restore();
  if (first) {
    show(first);
    save.start(first);
  }
  cleanups.push(() => {
    save.dispose();
    for (const each of editors) each.free();
  });
  const tab = {
    save,
    get editor() {
      if (!shown) throw new Error('No project open in tab');
      return shown;
    },
    get state() {
      return { kind: state.problem?.kind ?? (state.isDirty ? 'dirty' : 'clean'), reason: state.problem?.reason };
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
    place(map: string, x: number) {
      tab.editor.beginOnMap(map, 0, 'pencil', [x, 0], TREE, [0, 0, 1, 1]);
      tab.editor.commit();
      save.changed(tab.editor.revision(), map);
    },
    async edit(tool: string, args: object, revision = revisionOf(tab.editor)) {
      const [isError, text] = await save.edit(tool, JSON.stringify({ ...args, expected_revision: revision }));
      return { isError, answer: JSON.parse(text) };
    },
    async flushed() {
      window.dispatchEvent(new Event('pagehide'));
      await tab.settled('clean');
    },
    settled: (kind: string) => vi.waitFor(() => expect(tab.state.kind).toBe(kind)),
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
