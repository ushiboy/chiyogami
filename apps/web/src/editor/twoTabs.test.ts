// @vitest-environment jsdom
import { locks } from 'node:worker_threads';

import { IDBFactory, IDBObjectStore } from 'fake-indexeddb';
import { afterEach, beforeEach, describe, expect, it, onTestFinished, vi } from 'vitest';

import { Autosave } from './autosave';
import { WasmEditor } from './core';
import { closeTabs, failWrites, openTab } from './tabsForTests';
import { HERO, TOWN, TOWN_PROJECT, TREE } from './townForTests';

const LOST = 'Another tab saved this project first, so your last change was not saved. Make it again.';
const IMAGE_IS_OPEN = 'This image is open in another tab. Leave it there first.';
const PROJECT_IS_OPEN = 'An image of this project is open in another tab. Leave it there first.';
const PALETTE = new Uint8Array([0, 0, 0, 0]);

beforeEach(() => {
  vi.stubGlobal('indexedDB', new IDBFactory());
  Object.defineProperty(navigator, 'locks', { value: locks, configurable: true });
});

afterEach(async () => {
  closeTabs();
  await vi.waitFor(async () => expect((await locks.query()).held).toEqual([]));
  Reflect.deleteProperty(navigator, 'locks');
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

async function savedTown() {
  const file = WasmEditor.openJson(new TextEncoder().encode(TOWN_PROJECT));
  const tab = await openTab();
  await tab.save.replace(file);
  await tab.settled('clean');
  return tab;
}

async function record() {
  const reader = new Autosave({ onState: () => {}, onProject: () => {}, onNotice: () => {} });
  const saved = await reader.restore();
  reader.dispose();
  if (!saved) return undefined;
  const project = JSON.parse(new TextDecoder().decode(saved.json()));
  saved.free();
  return project;
}

async function row(image: number) {
  return (await record()).images[image].frames[0].cels[0].pixels;
}

async function editTheTownInTwoTabs() {
  const [one, two] = [await savedTown(), await openTab()];
  await one.open(HERO);
  await two.open(TREE);
  two.draw(TREE, 0);
  await two.flushed();
  one.draw(HERO, 1);
  return { one, two };
}

async function savedNames(): Promise<string[]> {
  return (await record()).images.map(({ name }: { name: string }) => name);
}

function addMoon(editor: WasmEditor) {
  editor.addImage('Moon', 1, 1, PALETTE);
}

async function addUnsaved() {
  const [one, two] = [await savedTown(), await openTab()];
  const writes = failWrites();
  const png = new WasmEditor('House', 2, 1, new Uint8Array([0, 0, 0, 0, 9, 9, 9, 255]));
  const [house] = png.images();
  png.renameImage(house, 'House');
  png.begin(house, 0, 0, 'pencil', [0, 0], 1);
  png.commit();
  await one.save.change((editor) => editor.addFirstImageOf(png));
  png.free();
  expect(one.state.kind).toBe('failed');
  return { one, two, writes, house };
}

function warned() {
  return !window.dispatchEvent(new Event('beforeunload', { cancelable: true }));
}

describe('REQ-011 two tabs', () => {
  it('keep what each drew on its own image, in whatever order they save', async () => {
    const [one, two] = [await savedTown(), await openTab()];
    await one.open(HERO);
    await two.open(TREE);
    for (const x of [0, 1]) {
      one.draw(HERO, x);
      two.draw(TREE, x, 2);
      await Promise.all([one.flushed(), two.flushed()]);
    }
    expect([await row(0), await row(1)]).toEqual(['0101', '020200000000']);
    one.save.leave();
    two.save.leave();
    await vi.waitFor(() => expect(one.editor.json()).toEqual(two.editor.json()));
    expect(await row(1)).toBe('020200000000');
  });

  it('do not edit one image at once: the second waits, then opens it with what the first saved', async () => {
    const [one, two] = [await savedTown(), await openTab()];
    const onWait = vi.fn();
    expect(await one.open(HERO, onWait)).toBe('open');
    expect(onWait).not.toHaveBeenCalled();
    const opening = two.open(HERO, onWait);
    await vi.waitFor(() => expect(onWait).toHaveBeenCalledOnce());
    one.draw(HERO, 1);
    one.save.leave();
    expect(await opening).toBe('open');
    expect(two.editor.pick(HERO, 0, 1, 0)).toBe(1);
    two.draw(HERO, 0, 0);
    await two.flushed();
    expect(await row(0)).toBe('0001');
  });

  it('let a tab stop waiting, and let the next one in when a tab closes', async () => {
    const [one, two] = [await savedTown(), await openTab()];
    await one.open(HERO);
    const onWait = vi.fn();
    const stopped = two.open(HERO, onWait);
    await vi.waitFor(() => expect(onWait).toHaveBeenCalledOnce());
    two.save.leave();
    expect(await stopped).toBeUndefined();
    const again = two.open(HERO, onWait);
    await vi.waitFor(() => expect(onWait).toHaveBeenCalledTimes(2));
    one.save.dispose();
    expect(await again).toBe('open');
  });

  it('keep an image that could not be saved to its tab until Retry saves it', async () => {
    const [one, two] = [await savedTown(), await openTab()];
    await one.open(HERO);
    one.draw(HERO, 1);
    const writes = failWrites();
    one.save.leave();
    await one.settled('failed');
    let isOpen = false;
    const opening = two.open(HERO).then(() => (isOpen = true));
    await expect(two.save.checkDeletable(HERO)).rejects.toThrow(IMAGE_IS_OPEN);
    await expect(two.save.checkReplaceable()).rejects.toThrow(PROJECT_IS_OPEN);
    expect(isOpen).toBe(false);
    expect(await one.open(HERO), 'the tab that has it can go on').toBe('open');
    one.save.leave();
    await one.settled('failed');
    writes.mockRestore();
    void one.save.retry();
    await opening;
    expect(two.editor.pick(HERO, 0, 1, 0)).toBe(1);
  });

  it('do not delete an image or replace the project while the other edits it', async () => {
    const [one, two] = [await savedTown(), await openTab()];
    await one.open(HERO);
    await expect(two.save.checkDeletable(HERO)).rejects.toThrow(IMAGE_IS_OPEN);
    await expect(two.save.deleteImage(HERO)).rejects.toThrow(IMAGE_IS_OPEN);
    await expect(two.save.checkReplaceable()).rejects.toThrow(PROJECT_IS_OPEN);
    const next = new WasmEditor('Next', 1, 1, PALETTE);
    await expect(two.save.replace(next)).rejects.toThrow(PROJECT_IS_OPEN);
    expect((await record()).images).toEqual(TOWN);
    await two.save.checkDeletable(TREE);
    await two.save.deleteImage(TREE);
    one.save.leave();
    await vi.waitFor(() => two.save.checkReplaceable());
    await two.save.replace(next);
    await two.settled('clean');
    expect((await record()).name).toBe('Next');
    await vi.waitFor(() => expect(one.editor.name()).toBe('Next'));
  });

  it('keep the new name of an image that the other edits', async () => {
    const [one, two] = [await savedTown(), await openTab()];
    await one.open(HERO);
    await two.save.change((editor) => editor.renameImage(HERO, 'Knight'));
    one.draw(HERO, 1);
    await one.flushed();
    expect([(await record()).images[0].name, one.names[0]]).toEqual(['Knight', 'Hero']);
    one.save.leave();
    await vi.waitFor(() => expect(one.names[0]).toBe('Knight'));
    expect(await row(0)).toBe('0101');
  });

  it('keep both an edit and changes to the list that are saved at the same time', async () => {
    const [one, two, three] = [await savedTown(), await openTab(), await openTab()];
    await one.open(HERO);
    one.draw(HERO, 1);
    await Promise.all([
      one.flushed(),
      two.save.change((editor) => editor.addImage('House', 1, 1, PALETTE)),
      three.save.change((editor) => editor.addImage('Moon', 1, 1, PALETTE)),
    ]);
    const { images } = await record();
    expect(images.map(({ name }: { name: string }) => name).toSorted()).toEqual(['Hero', 'House', 'Moon', 'Tree']);
    expect(await row(0)).toBe('0101');
  });

  it('refuse a change to an image the other deleted, and show the list as it is', async () => {
    vi.stubGlobal('BroadcastChannel', undefined);
    const [one, two] = [await savedTown(), await openTab()];
    await one.save.deleteImage(TREE);
    expect(two.names).toEqual(['Hero', 'Tree']);
    await expect(two.save.change((editor) => editor.renameImage(TREE, 'Oak'))).rejects.toThrow(/image/);
    expect([two.names, two.state.kind]).toEqual([['Hero'], 'clean']);
    expect(await two.open(TREE)).toBe('missing');
  });

  it('show on the images page what the other saved', async () => {
    const [one, two] = [await savedTown(), await openTab()];
    await one.open(HERO);
    one.draw(HERO, 1);
    await one.flushed();
    await vi.waitFor(() => expect(two.editor.pick(HERO, 0, 1, 0)).toBe(1));
  });

  it('do not bring what the other saved into the image being edited or its history', async () => {
    const [one, two] = [await savedTown(), await openTab()];
    await one.open(HERO);
    await two.open(TREE);
    one.draw(HERO, 1);
    const { editor } = one;
    two.draw(TREE, 0);
    await two.flushed();
    await one.flushed();
    expect([one.editor === editor, editor.canUndo(), editor.pick(TREE, 0, 0, 0)]).toEqual([true, true, 0]);
    editor.undo();
    one.save.changed(editor.revision(), HERO);
    await one.flushed();
    expect([await row(0), await row(1)]).toEqual(['0100', '010200000000']);
  });

  it('share the first project: opening its image saves it', async () => {
    const [one, two] = [await openTab(), await openTab()];
    expect(await record()).toBeUndefined();
    const [[first], [second]] = [one.editor.images(), two.editor.images()];
    const outcomes = await Promise.all([one.open(first), two.open(second)]);
    expect(outcomes).toEqual(['open', 'missing']);
    expect(two.editor.images()).toEqual([first]);
    expect((await record()).images[0].id).toBe(first);
  });
});

describe('REQ-011 a change to the list while another tab replaces the project', () => {
  const CHANGES = [
    ['adds', (tab) => tab.save.change((editor) => editor.addImage('House', 1, 1, PALETTE))],
    ['renames', (tab) => tab.save.change((editor) => editor.renameImage(HERO, 'Knight'))],
    ['deletes', (tab) => tab.save.deleteImage(HERO)],
  ] satisfies [string, (tab: Awaited<ReturnType<typeof openTab>>) => Promise<unknown>][];

  it.each(CHANGES)('%s nothing in a project that took its place, and shows that one', async (_what, act) => {
    vi.stubGlobal('BroadcastChannel', undefined);
    const [one, two] = [await savedTown(), await openTab()];
    const copy = { ...JSON.parse(TOWN_PROJECT), name: 'Copy', id: '00000000-0000-4000-8000-000000000009' };
    await one.save.replace(WasmEditor.openJson(new TextEncoder().encode(JSON.stringify(copy))));
    await one.settled('clean');
    const before = await record();
    await expect(act(two)).rejects.toThrow(LOST);
    expect([await record(), two.editor.name(), two.state.kind]).toEqual([before, 'Copy', 'clean']);
    await act(two);
    await two.settled('clean');
    expect((await record()).images).not.toEqual(before.images);
  });

  it.each(CHANGES)('%s nothing until the replacement is saved, except in the tab that replaces', async (_what, act) => {
    const [one, two] = [await savedTown(), await openTab()];
    failWrites();
    await one.save.replace(WasmEditor.openJson(new TextEncoder().encode(TOWN_PROJECT)));
    await one.settled('failed');
    const before = two.editor.json();
    await expect(act(two)).rejects.toThrow(PROJECT_IS_OPEN);
    expect([two.editor.json(), two.state.kind]).toEqual([before, 'clean']);
    await act(one);
    expect(one.editor.json()).not.toEqual(before);
  });

  it.each(CHANGES)('%s without keeping others from replacing the project when it is not saved', async (_what, act) => {
    const [one, two] = [await savedTown(), await openTab()];
    const writes = failWrites();
    await act(one);
    expect(one.state.kind).toBe('failed');
    writes.mockRestore();
    await vi.waitFor(() => two.save.checkReplaceable());
    await two.save.replace(new WasmEditor('Next', 1, 1, PALETTE));
    await two.settled('clean');
  });
});

describe('REQ-011 any mix of edits, page moves and failed saves in two tabs', () => {
  it.each([1, 2, 3, 4, 5, 6])(
    'ends with what was drawn last on each image and every image added once (seed %i)',
    async (seed) => {
      let state = seed;
      const pick = (count: number) => {
        state = (state * 48271) % 2147483647;
        return state % count;
      };
      const tabs = [await savedTown(), await openTab()];
      const shown: (string | undefined)[] = [undefined, undefined];
      const drawn = new Map([
        [HERO, [1, 0]],
        [TREE, [0, 2]],
      ]);
      const { put } = IDBObjectStore.prototype;
      let failures = 0;
      vi.spyOn(IDBObjectStore.prototype, 'put').mockImplementation(function (this: IDBObjectStore, ...args) {
        if (failures > 0) {
          failures--;
          throw new DOMException('Full storage', 'QuotaExceededError');
        }
        return put.apply(this, args);
      });
      let strokes = 0;
      const added: string[] = [];
      for (let step = 0; step < 120; step++) {
        const at = pick(2);
        const [tab, image] = [tabs[at], shown[at]];
        const action = pick(7);
        if (action === 0) failures = pick(3);
        else if (action === 1) window.dispatchEvent(new Event('pagehide'));
        else if (action === 2) await tab.save.retry();
        else if (image && action === 3) {
          tab.save.leave();
          shown[at] = undefined;
        } else if (!image && action === 4) {
          added.push(`Added ${step}`);
          await tab.save.change((editor) => editor.addImage(`Added ${step}`, 1, 1, PALETTE));
        } else if (image) {
          const [x, color] = [pick(2), pick(2)];
          tab.draw(image, x, color);
          strokes++;
          const pixels = drawn.get(image);
          if (pixels) pixels[x] = color;
        } else {
          const next = [HERO, TREE][pick(2)];
          const outcome = await new Promise((resolve) => {
            void tab.open(next, () => resolve('waits')).then(resolve);
          });
          if (outcome === 'open') shown[at] = next;
          else tab.save.leave();
          if (outcome === 'open') {
            const pixels = drawn.get(next) ?? [];
            expect([0, 1].map((x) => tab.editor.pick(next, 0, x, 0) ?? 0)).toEqual(pixels);
          }
        }
      }
      failures = 0;
      for (const tab of tabs) tab.save.leave();
      for (const tab of tabs) await tab.save.retry();
      await Promise.all(tabs.map((tab) => tab.settled('clean')));
      expect(strokes).toBeGreaterThan(5);
      const rows = [await row(0), await row(1)].map((pixels) => [
        Number(pixels.slice(1, 2)),
        Number(pixels.slice(3, 4)),
      ]);
      expect(rows).toEqual([drawn.get(HERO), drawn.get(TREE)]);
      expect((await savedNames()).toSorted()).toEqual(['Hero', 'Tree', ...added].toSorted());
    },
  );
});

describe('REQ-011 a save that does not fit or fails', () => {
  it('tells that both tabs together exceed the limit, keeps the drawing, and saves it once it is smaller', async () => {
    const file = new WasmEditor('Large', 1024, 1024, PALETTE);
    const [large] = file.images();
    for (let layer = 0; layer < 5; layer++) file.layer(large, 0, 'add');
    file.addImage('Other', 1000, 900, PALETTE);
    const [, other] = file.images();
    const one = await openTab();
    await one.save.replace(file);
    await one.settled('clean');
    const two = await openTab();
    await one.open(large);
    await two.open(other);
    two.editor.layer(other, 0, 'add');
    two.save.changed(two.editor.revision(), other);
    await two.flushed();
    one.editor.layer(large, 0, 'add');
    one.save.changed(one.editor.revision(), large);
    window.dispatchEvent(new Event('pagehide'));
    await one.settled('failed');
    expect(one.state).toMatchObject({ reason: expect.stringMatching(/other tabs .*16 MiB/) });
    const layersOf = (index: number) => record().then(({ images }) => images[index].layers.length);
    expect([JSON.parse(one.editor.layers(large)).length, await layersOf(0), await layersOf(1)]).toEqual([7, 6, 2]);
    one.editor.undo();
    one.editor.layer(large, 0, 'visibility');
    one.save.changed(one.editor.revision(), large);
    await one.save.retry();
    await one.settled('clean');
    expect([(await record()).images[0].layers[0].visible, await layersOf(1)]).toEqual([false, 2]);
  }, 30_000);

  it('undoes only the change to the list that another tab came before, and asks for it again', async () => {
    const [one, two] = [await savedTown(), await openTab()];
    await one.open(TREE);
    const writes = failWrites();
    one.draw(TREE, 0);
    one.save.leave();
    await one.settled('failed');
    await one.save.change((editor) => editor.renameImage(HERO, 'Knight'));
    expect([one.names, one.state.kind]).toEqual([['Knight', 'Tree'], 'failed']);
    writes.mockRestore();
    await two.save.change((editor) => editor.addImage('House', 1, 1, PALETTE));
    await one.save.retry();
    await one.settled('clean');
    expect([one.notices, one.names]).toEqual([[LOST], ['Hero', 'Tree', 'House']]);
    expect(await row(1), 'the drawing is not a change to the list').toBe('010200000000');
  });

  it('keeps a change to the list that no other tab came before, and saves it on Retry', async () => {
    const one = await savedTown();
    const writes = failWrites();
    await one.save.change((editor) => editor.renameImage(HERO, 'Knight'));
    expect([one.names[0], one.state.kind]).toEqual(['Knight', 'failed']);
    writes.mockRestore();
    await one.save.retry();
    await one.settled('clean');
    expect([(await record()).images[0].name, one.notices]).toEqual(['Knight', []]);
  });

  it('tells in the image page that a change to the list was not saved, and saves the drawing', async () => {
    const [one, two] = [await savedTown(), await openTab()];
    const writes = failWrites();
    await one.save.change((editor) => editor.renameImage(TREE, 'Oak'));
    expect(await one.open(HERO)).toBe('open');
    writes.mockRestore();
    await two.save.change((editor) => editor.addImage('House', 1, 1, PALETTE));
    one.draw(HERO, 1);
    await one.save.retry();
    expect(one.state).toEqual({ kind: 'failed', reason: LOST });
    expect([await row(0), (await record()).images[1].name]).toEqual(['0101', 'Tree']);
    one.save.leave();
    await one.save.retry();
    expect([one.state.kind, one.names, one.notices]).toEqual(['clean', ['Hero', 'Tree', 'House'], [LOST]]);
  });

  it('saves in time what is drawn while it tells that a change to the list was not saved', async () => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
    onTestFinished(() => void vi.useRealTimers());
    const [one, two] = [await savedTown(), await openTab()];
    const writes = failWrites();
    await one.save.change((editor) => editor.renameImage(TREE, 'Oak'));
    await one.open(HERO);
    writes.mockRestore();
    await two.save.change((editor) => editor.addImage('House', 1, 1, PALETTE));
    one.draw(HERO, 1);
    const { openWithImages } = WasmEditor.prototype;
    vi.spyOn(WasmEditor.prototype, 'openWithImages').mockImplementationOnce(function (this: WasmEditor, ...args) {
      const opened = openWithImages.apply(this, args);
      queueMicrotask(() => one.draw(HERO, 0, 0));
      return opened;
    });
    await one.save.retry();
    expect(await row(0)).toBe('0101');
    vi.advanceTimersByTime(5000);
    await vi.waitFor(async () => expect(await row(0)).toBe('0001'));
  });

  it('opens no image while the project it had read cannot be read, until Retry reads what the other tab saved', async () => {
    vi.stubGlobal('BroadcastChannel', undefined);
    const [one, two] = [await savedTown(), await openTab()];
    await two.save.change((editor) => editor.renameImage(TREE, 'Oak'));
    const fails = vi.spyOn(indexedDB, 'open').mockImplementation(() => {
      throw new Error('Storage is busy');
    });
    expect(await one.open(HERO)).toBe('unread');
    expect(one.state).toEqual({ kind: 'unavailable', reason: 'Storage is busy', dirty: false });
    fails.mockRestore();
    expect(await one.open(HERO), 'nothing was read since').toBe('unread');
    one.save.leave();
    await one.save.retry();
    expect([one.state.kind, one.names]).toEqual(['clean', ['Hero', 'Oak']]);
    expect(await one.open(HERO)).toBe('open');
  });

  it('opens no image either when only bringing what the other tab saved fails', async () => {
    vi.stubGlobal('BroadcastChannel', undefined);
    const [one, two] = [await savedTown(), await openTab()];
    await two.save.change((editor) => editor.renameImage(TREE, 'Oak'));
    const { get } = IDBObjectStore.prototype;
    vi.spyOn(IDBObjectStore.prototype, 'get').mockImplementation(function (this: IDBObjectStore, key) {
      if (key === 'latest') throw new Error('Storage is busy');
      return get.call(this, key);
    });
    expect(await one.open(HERO)).toBe('unread');
  });

  it('opens the image whose latest state is only here while storage cannot be read, and no other', async () => {
    const one = await savedTown();
    await one.open(HERO);
    one.draw(HERO, 1);
    failWrites();
    one.save.leave();
    await one.settled('failed');
    vi.spyOn(indexedDB, 'open').mockImplementation(() => {
      throw new Error('Storage is busy');
    });
    expect(await one.open(TREE)).toBe('unread');
    expect(await one.open(HERO)).toBe('open');
  });

  it('shares the project that starts afresh after unreadable data was deleted, which waits until no other tab edits', async () => {
    const [one] = [await openTab()];
    vi.spyOn(WasmEditor.prototype, 'json').mockReturnValueOnce(new Uint8Array([123]));
    await one.open(one.editor.images()[0]);
    const [two, three] = [await openTab(), await openTab()];
    const { state } = two;
    expect(state.kind).toBe('recovery');
    await two.save.discard();
    expect(two.state).toEqual({ ...state, reason: PROJECT_IS_OPEN });
    expect((await openTab()).state, 'the saved data is still there').toEqual(state);
    one.save.leave();
    await vi.waitFor(() => two.save.checkReplaceable());
    await two.save.discard();
    expect(two.state.kind).toBe('clean');
    await two.open(two.editor.images()[0]);
    await two.settled('clean');
    two.save.leave();
    await vi.waitFor(() => three.save.checkReplaceable());
    await three.save.discard();
    expect((await record())?.name).toBe('Untitled');
  });

  it('does not open another image that may be out of date before what is unsaved is saved', async () => {
    const [one, two] = [await savedTown(), await openTab()];
    await one.open(HERO);
    one.draw(HERO, 1);
    const writes = failWrites();
    one.save.leave();
    await one.settled('failed');
    expect(await one.open(TREE), 'no other tab wrote').toBe('open');
    one.save.leave();
    writes.mockRestore();
    await two.open(TREE);
    two.draw(TREE, 0);
    two.save.leave();
    await two.settled('clean');
    failWrites();
    expect(await one.open(TREE)).toBe('behind');
    one.save.leave();
    vi.restoreAllMocks();
    await one.save.retry();
    expect(await one.open(TREE)).toBe('open');
    expect([one.editor.pick(TREE, 0, 0, 0), await row(0)]).toEqual([1, '0101']);
  });

  it('replaces the project although an image could not be saved, and saves the new one on Retry', async () => {
    const one = await savedTown();
    await one.open(HERO);
    one.draw(HERO, 1);
    const writes = failWrites();
    one.save.leave();
    await one.settled('failed');
    await one.save.checkReplaceable();
    await one.save.replace(new WasmEditor('Next', 1, 1, PALETTE));
    await one.settled('failed');
    await one.save.replace(new WasmEditor('Later', 1, 1, PALETTE));
    await one.settled('failed');
    writes.mockRestore();
    await one.save.retry();
    await one.settled('clean');
    expect((await record()).name).toBe('Later');
  });

  it('replaces what another tab saved in between without a word', async () => {
    vi.stubGlobal('BroadcastChannel', undefined);
    const [one, two] = [await savedTown(), await openTab()];
    await two.save.change((editor) => editor.renameImage(HERO, 'Knight'));
    await one.save.replace(new WasmEditor('Next', 1, 1, PALETTE));
    await one.settled('clean');
    expect([one.editor.name(), (await record()).name]).toEqual(['Next', 'Next']);
  });

  it('keeps both images that could not be saved, and the name another tab gave one', async () => {
    const [one, two] = [await savedTown(), await openTab()];
    const writes = failWrites();
    for (const [image, x] of [
      [HERO, 1],
      [TREE, 0],
    ] as const) {
      await one.open(image);
      one.draw(image, x);
      one.save.leave();
      await one.settled('failed');
    }
    writes.mockRestore();
    await two.save.change((editor) => editor.renameImage(HERO, 'Knight'));
    await one.save.retry();
    await one.settled('clean');
    expect([await row(0), await row(1), await savedNames()]).toEqual(['0101', '010200000000', ['Knight', 'Tree']]);
  });

  it('keeps an image from being opened or deleted elsewhere until its deletion is saved', async () => {
    const [one, two] = [await savedTown(), await openTab()];
    const writes = failWrites();
    await one.save.deleteImage(TREE);
    await one.settled('failed');
    await expect(two.save.checkDeletable(TREE)).rejects.toThrow(IMAGE_IS_OPEN);
    await expect(two.save.deleteImage(TREE)).rejects.toThrow(IMAGE_IS_OPEN);
    const onWait = vi.fn();
    const opening = two.open(TREE, onWait);
    await vi.waitFor(() => expect(onWait).toHaveBeenCalled());
    writes.mockRestore();
    await one.save.retry();
    expect(await opening).toBe('missing');
  });

  it('refuses to replace while the other edits too, and keeps the drawing until Retry saves it', async () => {
    const [one, two] = [await savedTown(), await openTab()];
    await one.open(HERO);
    await two.open(TREE);
    one.draw(HERO, 1);
    const writes = failWrites();
    one.save.leave();
    await one.settled('failed');
    const next = new WasmEditor('Next', 1, 1, PALETTE);
    await expect(one.save.replace(next)).rejects.toThrow(PROJECT_IS_OPEN);
    await expect(two.save.checkDeletable(HERO)).rejects.toThrow(IMAGE_IS_OPEN);
    two.save.leave();
    writes.mockRestore();
    await one.save.retry();
    await one.settled('clean');
    expect(await row(0)).toBe('0101');
    await vi.waitFor(() => one.save.checkReplaceable());
    await one.save.replace(next);
  });

  it('deletes an image that was left just before', async () => {
    const one = await savedTown();
    await one.open(TREE);
    one.draw(TREE, 0);
    one.save.leave();
    await one.save.deleteImage(TREE);
    expect(one.names).toEqual(['Hero']);
  });

  it('keeps the project reserved until its replacement is saved', async () => {
    const [one, two] = [await savedTown(), await openTab()];
    const writes = failWrites();
    await one.save.replace(new WasmEditor('Next', 1, 1, PALETTE));
    await one.settled('failed');
    const onWait = vi.fn();
    const opening = two.open(HERO, onWait);
    await vi.waitFor(() => expect(onWait).toHaveBeenCalledOnce());
    const [image] = one.editor.images();
    expect(await one.open(image), 'the tab that replaces it can edit').toBe('open');
    one.draw(image, 0, 0);
    writes.mockRestore();
    await one.save.retry();
    await one.settled('clean');
    expect(await opening).toBe('missing');
    expect((await record()).name).toBe('Next');
    await expect(two.save.checkReplaceable()).rejects.toThrow(PROJECT_IS_OPEN);
  });

  it('opens its own image although its replacement is not saved and another tab waits for that image', async () => {
    const [one, two] = [await savedTown(), await openTab()];
    const writes = failWrites();
    await one.save.replace(WasmEditor.openJson(new TextEncoder().encode(TOWN_PROJECT)));
    await one.settled('failed');
    const onWait = vi.fn();
    const opening = two.open(HERO, onWait);
    await vi.waitFor(() => expect(onWait).toHaveBeenCalledOnce());
    let outcome: unknown;
    void one.open(HERO).then((answer) => (outcome = answer));
    await vi.waitFor(() => expect(outcome).toBe('open'));
    one.draw(HERO, 1);
    writes.mockRestore();
    await one.save.retry();
    one.save.leave();
    expect(await opening).toBe('open');
    expect(two.editor.pick(HERO, 0, 1, 0)).toBe(1);
  });
});

describe('REQ-011 an image added here that could not be saved before another tab saved', () => {
  it.each([
    ['the images page is shown', undefined, '0100'],
    ['another image is edited', HERO, '0100'],
    ['it is edited itself', 'house', '0101'],
  ])('is saved after the images saved there while %s', async (_where, opened, pixels) => {
    const { one, two, writes, house } = await addUnsaved();
    const image = opened === 'house' ? house : opened;
    if (image) expect(await one.open(image)).toBe('open');
    if (image) one.draw(image, 1);
    writes.mockRestore();
    await two.save.change(addMoon);
    await one.save.retry();
    await one.settled('clean');
    expect([await savedNames(), await row(3)]).toEqual([['Hero', 'Tree', 'Moon', 'House'], pixels]);
    expect(await row(0)).toBe(image === HERO ? '0101' : '0100');
    one.save.leave();
    await vi.waitFor(() => expect(one.names).toEqual(['Hero', 'Tree', 'Moon', 'House']));
    expect(one.notices).toEqual([]);
  });

  it.each(['images', 'image'])(
    'stays while only a new name and a deletion are undone, on the %s page',
    async (page) => {
      const { one, two, writes } = await addUnsaved();
      await one.save.change((editor) => editor.renameImage(HERO, 'Knight'));
      await one.save.deleteImage(TREE);
      if (page === 'image') await one.open(HERO);
      writes.mockRestore();
      await two.save.change(addMoon);
      await one.save.retry();
      expect(await savedNames()).toEqual(['Hero', 'Tree', 'Moon', 'House']);
      if (page === 'image') expect(one.state).toEqual({ kind: 'failed', reason: LOST });
      one.save.leave();
      await one.save.retry();
      expect([one.state.kind, one.names, one.notices]).toEqual(['clean', ['Hero', 'Tree', 'Moon', 'House'], [LOST]]);
    },
  );

  it('is saved with the name given since, and asks for nothing to be made again', async () => {
    const { one, two, writes, house } = await addUnsaved();
    await one.save.change((editor) => editor.renameImage(house, 'Hut'));
    writes.mockRestore();
    await two.save.change(addMoon);
    await one.save.retry();
    expect([one.state.kind, await savedNames(), one.notices]).toEqual(['clean', ['Hero', 'Tree', 'Moon', 'Hut'], []]);
  });

  it('is not written again once it was saved and another tab deleted it', async () => {
    const { one, two, writes, house } = await addUnsaved();
    writes.mockRestore();
    await one.save.retry();
    await vi.waitFor(() => expect(two.names).toContain('House'));
    Reflect.deleteProperty(navigator, 'locks');
    await one.open(house);
    await two.save.deleteImage(house);
    one.draw(house, 1);
    await one.save.retry();
    expect(one.state).toMatchObject({ kind: 'failed', reason: 'the saved project no longer has this image' });
    expect(await savedNames()).toEqual(['Hero', 'Tree']);
  });

  it('stays here with a failed save when the project is full', async () => {
    const { one, two, writes, house } = await addUnsaved();
    writes.mockRestore();
    await two.save.change((editor) => {
      while (editor.images().length < 64) addMoon(editor);
    });
    await one.save.retry();
    expect(one.state).toMatchObject({ kind: 'failed', reason: expect.stringMatching(/at most 64 images/) });
    expect([one.editor.pick(house, 0, 0, 0), (await savedNames()).includes('House')]).toEqual([1, false]);
  });

  it('stays here and does not go into another project that took the place of this one', async () => {
    const { one, two, writes, house } = await addUnsaved();
    writes.mockRestore();
    await two.save.replace(new WasmEditor('Next', 1, 1, PALETTE));
    await two.settled('clean');
    await one.save.retry();
    expect(one.state).toMatchObject({ kind: 'failed', reason: expect.stringMatching(/another project/) });
    expect([await savedNames(), one.editor.pick(house, 0, 0, 0)]).toEqual([['Image 1'], 1]);
  });
});

describe('REQ-011 a merging save takes several tasks', () => {
  it('saves what is drawn in between with the next save', async () => {
    const { one } = await editTheTownInTwoTabs();
    const { openWithImages } = WasmEditor.prototype;
    vi.spyOn(WasmEditor.prototype, 'openWithImages').mockImplementationOnce(function (this: WasmEditor, ...args) {
      const opened = openWithImages.apply(this, args);
      queueMicrotask(() => one.draw(HERO, 0, 0));
      return opened;
    });
    await one.flushed();
    expect([await row(0), await row(1)]).toEqual(['0001', '010200000000']);
  });

  it.each(['open', 'write', 'put'] as const)(
    'leaves the last record as it was and warns when it stops at %s',
    async (step) => {
      const { one } = await editTheTownInTwoTabs();
      const before = await record();
      const warnings: boolean[] = [];
      const stop = () => {
        warnings.push(warned());
        throw new Error('Out of memory');
      };
      if (step === 'open') vi.spyOn(WasmEditor.prototype, 'openWithImages').mockImplementationOnce(stop);
      if (step === 'write') {
        const { openWithImages } = WasmEditor.prototype;
        vi.spyOn(WasmEditor.prototype, 'openWithImages').mockImplementationOnce(function (this: WasmEditor, ...args) {
          return Object.assign(openWithImages.apply(this, args), { json: stop });
        });
      }
      if (step === 'put') {
        const { put } = IDBObjectStore.prototype;
        vi.spyOn(IDBObjectStore.prototype, 'put').mockImplementationOnce(function (this: IDBObjectStore, ...args) {
          const request = put.apply(this, args);
          request.addEventListener('success', () => {
            warnings.push(warned());
            this.transaction.abort();
          });
          return request;
        });
      }
      window.dispatchEvent(new Event('pagehide'));
      await one.settled('failed');
      expect(warnings, 'nothing is saved yet').toEqual([true]);
      expect([await record(), warned()]).toEqual([before, true]);
      await one.save.retry();
      await one.settled('clean');
      expect([await row(0), await row(1), warned()]).toEqual(['0101', '010200000000', false]);
    },
  );

  it('lets the other tab save after it, not in between', async () => {
    const { one, two } = await editTheTownInTwoTabs();
    two.draw(TREE, 1);
    await Promise.all([one.flushed(), two.flushed()]);
    expect([await row(0), await row(1)]).toEqual(['0101', '010100000000']);
  });
});

describe('REQ-011 one tab', () => {
  it('saves without reading the project again', async () => {
    const one = await savedTown();
    const get = vi.spyOn(IDBObjectStore.prototype, 'get');
    await one.open(HERO);
    one.draw(HERO, 1);
    await one.flushed();
    one.save.leave();
    await one.open(TREE);
    expect(get.mock.calls.filter(([key]) => key === 'latest')).toEqual([]);
  });

  it('opens a record saved before records had numbers, and goes on from it', async () => {
    await savedTown();
    await new Promise<void>((resolve) => {
      const request = indexedDB.open('chiyogami:');
      request.addEventListener('success', () => {
        const tx = request.result.transaction('projects', 'readwrite');
        tx.objectStore('projects').delete('serial');
        tx.addEventListener('complete', () => {
          request.result.close();
          resolve();
        });
      });
    });
    const [one, two] = [await openTab(), await openTab()];
    expect(one.names).toEqual(['Hero', 'Tree']);
    await one.open(HERO);
    await two.open(TREE);
    one.draw(HERO, 1);
    await one.flushed();
    two.draw(TREE, 0);
    await two.flushed();
    expect([await row(0), await row(1)]).toEqual(['0101', '010200000000']);
  });
});

describe.each([
  ['are missing', undefined],
  ['refuse', { request: () => Promise.reject(new Error('No')), query: () => Promise.reject(new Error('No')) }],
])('REQ-011 when Web Locks %s and there is no BroadcastChannel', (_how, value) => {
  beforeEach(() => {
    if (value) Object.defineProperty(navigator, 'locks', { value, configurable: true });
    else Reflect.deleteProperty(navigator, 'locks');
    vi.stubGlobal('BroadcastChannel', undefined);
  });

  it('two tabs keep different images, and the later save of the same image', async () => {
    const [one, two, three] = [await savedTown(), await openTab(), await openTab()];
    expect([await one.open(HERO), await two.open(TREE), await three.open(HERO)]).toEqual(['open', 'open', 'open']);
    one.draw(HERO, 1);
    await one.flushed();
    two.draw(TREE, 0);
    await two.flushed();
    three.draw(HERO, 0, 0);
    await three.flushed();
    expect([await row(0), await row(1)]).toEqual(['0000', '010200000000']);
  });

  it.each(['deleted', 'replaced'])(
    'an image %s by another tab is not written, and stays where it was drawn',
    async (how) => {
      const [one, two] = [await savedTown(), await openTab()];
      await one.open(HERO);
      if (how === 'deleted') await two.save.deleteImage(HERO);
      else await two.save.replace(new WasmEditor('Next', 1, 1, PALETTE));
      await two.settled('clean');
      const after = await record();
      one.draw(HERO, 1);
      window.dispatchEvent(new Event('pagehide'));
      await one.settled('failed');
      expect(one.state).toMatchObject({ reason: expect.stringMatching(/another project|no longer has this image/) });
      expect([await record(), one.editor.pick(HERO, 0, 1, 0)]).toEqual([after, 1]);
    },
  );
});
