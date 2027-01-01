// @vitest-environment jsdom
import { locks } from 'node:worker_threads';

import { IDBFactory, IDBObjectStore } from 'fake-indexeddb';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { Autosave } from './autosave';
import { WasmEditor } from './core';
import { closeTabs, failWrites, openTab } from './tabsForTests';
import {
  HERO,
  projectWithImage,
  TOWN_PROJECT,
  TOWN_WITH_MAP,
  townWithMapAsLargeAsCanBeSaved,
  TREE,
  VILLAGE,
} from './townForTests';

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

async function savedTown(project = TOWN_PROJECT) {
  const file = WasmEditor.openJson(new TextEncoder().encode(project));
  const tab = await openTab();
  await tab.save.replace(file);
  await tab.settled('clean');
  return tab;
}

async function record() {
  const reader = new Autosave({ onState: () => {}, onProject: () => {}, onEdit: () => {} });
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

async function rowsOf(map = 0) {
  return (await record()).maps[map].cells[0].rows;
}

function imageOf(editor: WasmEditor, image: number) {
  return JSON.parse(new TextDecoder().decode(editor.json())).images[image];
}

function tilesOf({ tiles }: { tiles: unknown }) {
  return tiles;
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

function rename(image: string, name: string) {
  return (editor: WasmEditor) => editor.renameItem(image, name);
}

async function failedHero() {
  const [one, two] = [await savedTown(), await openTab()];
  await one.open(HERO);
  one.draw(HERO, 1);
  const writes = failWrites();
  one.save.leave();
  await one.settled('failed');
  return { one, two, writes };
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

  it('keep the map and the tiles of the images they save', async () => {
    const [one, two] = [await savedTown(TOWN_WITH_MAP), await openTab()];
    await one.open(HERO);
    await two.open(TREE);
    one.draw(HERO, 1);
    two.draw(TREE, 0);
    await Promise.all([one.flushed(), two.flushed()]);
    const { images, maps } = JSON.parse(TOWN_WITH_MAP);
    const saved = await record();
    expect([await row(0), await row(1)]).toEqual(['0101', '010200000000']);
    expect([saved.maps, saved.images.map(tilesOf)]).toEqual([maps, images.map(tilesOf)]);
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
    const { one, two, writes } = await failedHero();
    const onWait = vi.fn();
    const opening = two.open(HERO, onWait);
    await vi.waitFor(() => expect(onWait).toHaveBeenCalledOnce());
    expect(await one.open(HERO), 'the tab that has it can go on').toBe('open');
    one.save.leave();
    await one.settled('failed');
    writes.mockRestore();
    await one.save.retry();
    expect(await opening).toBe('open');
    expect(two.editor.pick(HERO, 0, 1, 0)).toBe(1);
  });

  it.each([
    ['deletes', /no longer has this image/, (editor: WasmEditor) => editor.deleteItem(HERO)],
    ['replaces the project of', /another project/, undefined],
  ])(
    'are not in the way when the other %s the image being edited, whose drawing stays there',
    async (_how, reason, edit) => {
      const [one, two] = [await savedTown(), await openTab()];
      await one.open(HERO);
      if (edit) await two.save.change(edit);
      else await two.save.replace(projectWithImage('Next', 1, 1, PALETTE));
      await two.settled('clean');
      const after = await record();
      one.draw(HERO, 1);
      await one.save.retry();
      expect(one.state).toMatchObject({ kind: 'failed', reason: expect.stringMatching(reason) });
      one.save.leave();
      await one.save.retry();
      expect([await record(), one.state.kind, one.editor.pick(HERO, 0, 1, 0), warned()]).toEqual([
        after,
        'failed',
        1,
        true,
      ]);
    },
  );

  it('keep the new name of an image that the other edits', async () => {
    const [one, two] = [await savedTown(), await openTab()];
    await one.open(HERO);
    await two.save.change(rename(HERO, 'Knight'));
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
    await one.save.change((editor) => editor.deleteItem(TREE));
    expect(two.names).toEqual(['Hero', 'Tree']);
    await expect(two.save.change(rename(TREE, 'Oak'))).rejects.toThrow(/image/);
    expect([two.names, two.state.kind]).toEqual([['Hero'], 'clean']);
    expect(await two.open(TREE)).toBe('missing');
  });

  it.each(['at once', 'on return without BroadcastChannel'])(
    'show on the images page what the other saved, %s',
    async (when) => {
      if (when !== 'at once') vi.stubGlobal('BroadcastChannel', undefined);
      const [one, two] = [await savedTown(), await openTab()];
      await one.open(HERO);
      one.draw(HERO, 1);
      await one.save.retry();
      if (when !== 'at once') window.dispatchEvent(new Event('focus'));
      await vi.waitFor(() => expect(two.editor.pick(HERO, 0, 1, 0)).toBe(1));
    },
  );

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

  it('share a newly created project across tabs that started empty and sync a project rename', async () => {
    const [one, two] = [await openTab(), await openTab()];
    await one.save.replace(new WasmEditor('First'));
    await vi.waitFor(() => expect(two.editor.name()).toBe('First'));
    await two.save.change((project) => project.renameProject('Renamed'));
    await vi.waitFor(() => expect(one.editor.name()).toBe('Renamed'));
    expect((await record()).name).toBe('Renamed');
  });

  it('does not delete a newer valid project when another tab discards an older corrupt save', async () => {
    await new Promise<void>((resolve, reject) => {
      const opening = indexedDB.open('chiyogami:');
      opening.addEventListener('upgradeneeded', () => opening.result.createObjectStore('projects'));
      opening.addEventListener('error', () => reject(opening.error));
      opening.addEventListener('success', () => {
        const database = opening.result;
        const tx = database.transaction('projects', 'readwrite');
        tx.objectStore('projects').put(new TextEncoder().encode('{bad'), 'latest');
        tx.objectStore('projects').put(1, 'serial');
        tx.addEventListener('complete', () => {
          database.close();
          resolve();
        });
      });
    });
    const tabA = await openTab();
    expect(tabA.state.kind).toBe('recovery');
    const tabB = await openTab();
    await tabB.save.discard();
    await tabB.save.replace(new WasmEditor('FromTabB'));
    await tabA.save.discard();
    expect([tabA.state.kind, tabA.editor.name(), (await record()).name]).toEqual(['clean', 'FromTabB', 'FromTabB']);
  });
});

describe('REQ-011 and REQ-020 a map in two tabs', () => {
  it('keeps what one placed on the map and the other drew on an image, in whatever order they save', async () => {
    const [one, two] = [await savedTown(TOWN_WITH_MAP), await openTab()];
    expect(await one.open(VILLAGE)).toBe('open');
    await two.open(TREE);
    for (const x of [0, 2]) {
      one.place(VILLAGE, x);
      two.draw(TREE, x, 2);
      await Promise.all([one.flushed(), two.flushed()]);
    }
    expect([await rowsOf(), await row(1)]).toEqual([
      [
        [1, 1, 1],
        [0, 6, 7],
      ],
      '020202000000',
    ]);
    one.save.leave();
    two.save.leave();
    await vi.waitFor(() => expect(one.editor.json()).toEqual(two.editor.json()));
  });

  it('takes in the picture that the other saved, and undoes and redoes what was placed here', async () => {
    const [one, two] = [await savedTown(TOWN_WITH_MAP), await openTab()];
    await one.open(VILLAGE);
    one.place(VILLAGE, 2);
    await two.open(TREE);
    two.draw(TREE, 0, 2);
    await two.save.change((editor) => editor.renameItem(TREE, 'Oak'));
    await vi.waitFor(() => expect(one.names).toEqual(['Hero', 'Oak']));
    await one.flushed();
    const oak = (await record()).images[1];
    expect(imageOf(one.editor, 1)).toEqual(oak);
    const placed = async () => {
      one.save.changed(one.editor.revision(), VILLAGE);
      await one.flushed();
      expect((await record()).images[1]).toEqual(oak);
      return (await rowsOf())[0];
    };
    expect(await placed()).toEqual([8, 1, 1]);
    one.editor.undo();
    expect(await placed()).toEqual([8, 1, 0]);
    one.editor.redo();
    expect(await placed()).toEqual([8, 1, 1]);
  });

  it('takes it in during a stroke, which goes on', async () => {
    const [one, two] = [await savedTown(TOWN_WITH_MAP), await openTab()];
    await one.open(VILLAGE);
    one.editor.beginOnMap(VILLAGE, 0, 'pencil', [0, 1], TREE, [0, 0, 1, 1]);
    await two.save.change(rename(TREE, 'Oak'));
    await vi.waitFor(() => expect(one.names).toEqual(['Hero', 'Oak']));
    one.editor.drag(1, 0);
    one.editor.commit();
    one.save.changed(one.editor.revision(), VILLAGE);
    await one.flushed();
    expect([await savedNames(), (await rowsOf())[1]]).toEqual([
      ['Hero', 'Oak'],
      [1, 1, 7],
    ]);
  });

  it('is given back when it is left with floating tiles that are too large to be placed', async () => {
    const [one, two] = [await savedTown(townWithMapAsLargeAsCanBeSaved()), await openTab()];
    await one.open(VILLAGE);
    one.editor.selection(VILLAGE, undefined, 0, 'copy', [0, 0, 1, 1]);
    one.editor.paste(VILLAGE, undefined, 0, 2, 0);
    expect(() => one.save.leave()).toThrow(expect.objectContaining({ name: 'ResourceLimit' }));
    expect(await two.open(VILLAGE)).toBe('open');
    expect((await rowsOf())[0]).toEqual([71, 1, 0]);
    await one.save.change(rename(TREE, 'Oa'));
    expect(one.names[1]).toBe('Oa');
  });

  it('reads the project of the other once, and saves what is placed then as it is here', async () => {
    const [one, two] = [await savedTown(TOWN_WITH_MAP), await openTab()];
    await one.open(VILLAGE);
    await two.save.change(rename(TREE, 'Oak'));
    await vi.waitFor(() => expect(one.names).toEqual(['Hero', 'Oak']));
    const takeSaved = vi.spyOn(WasmEditor.prototype, 'takeSaved');
    one.place(VILLAGE, 2);
    await one.flushed();
    expect([takeSaved.mock.contexts.includes(one.editor), await savedNames()]).toEqual([false, ['Hero', 'Oak']]);
    expect((await rowsOf())[0]).toEqual([8, 1, 1]);
  });

  it('is edited in one of them at a time: the second waits, then opens it with what the first saved', async () => {
    const [one, two] = [await savedTown(TOWN_WITH_MAP), await openTab()];
    await one.open(VILLAGE);
    const onWait = vi.fn();
    const opening = two.open(VILLAGE, onWait);
    await vi.waitFor(() => expect(onWait).toHaveBeenCalledOnce());
    one.place(VILLAGE, 2);
    one.save.leave();
    expect(await opening).toBe('open');
    expect([...two.editor.pickTile(VILLAGE, 2, 0)]).toEqual([1, 0, 0]);
  });

  it.each(['untouched', 'edited'])('stays as it is where the other deleted it, with the reason (%s)', async (state) => {
    const [one, two] = [await savedTown(TOWN_WITH_MAP), await openTab()];
    await one.open(VILLAGE);
    if (state === 'edited') one.place(VILLAGE, 2);
    await two.save.change((editor) => editor.deleteItem(VILLAGE));
    window.dispatchEvent(new Event('pagehide'));
    await one.settled('failed');
    expect([...one.editor.maps()]).toEqual([VILLAGE]);
    expect(one.state.reason).toBe('the saved project no longer has this map');
  });

  it('is not saved over tiles that the other changed, and stays here with the reason', async () => {
    const [one, two] = [await savedTown(TOWN_WITH_MAP), await openTab()];
    await one.open(VILLAGE);
    await two.save.change((editor) => {
      for (const y of [0, 1]) {
        editor.beginOnMap(VILLAGE, 0, 'eraser', [0, y], TREE, [0, 0, 1, 1]);
        editor.drag(2, 0);
        editor.commit();
      }
      editor.setTileSize(TREE, 3, 1);
    });
    const before = await record();
    expect(before.images[1].tiles.width).toBe(3);
    one.place(VILLAGE, 2);
    window.dispatchEvent(new Event('pagehide'));
    await one.settled('failed');
    expect(one.state.reason).toBe('This map uses tiles that were changed or deleted in another tab');
    expect([await record(), [...one.editor.pickTile(VILLAGE, 2, 0)]]).toEqual([before, [1, 0, 0]]);
  });

  it('tells that an added map could not be saved instead of losing it', async () => {
    const [one, two] = [await savedTown(TOWN_WITH_MAP), await openTab()];
    const writes = failWrites();
    await one.save.change((editor) => editor.addMap('Forest', 2, 2, 1, 1));
    await one.settled('failed');
    writes.mockRestore();
    await two.save.change(rename(TREE, 'Oak'));
    await one.save.retry();
    expect([one.state.reason, one.editor.maps().length]).toEqual(['the saved project no longer has this map', 2]);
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
    const file = projectWithImage('Large', 1024, 1024, PALETTE);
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

  it('keeps a drawing and changes to the list that could not be saved, and saves them all on Retry', async () => {
    const { one, writes } = await failedHero();
    await one.save.change(rename(TREE, 'Oak'));
    await one.save.change(addMoon);
    expect(await one.open(TREE), 'no other tab wrote').toBe('open');
    one.draw(TREE, 0);
    one.save.leave();
    expect([one.names, one.state.kind, await savedNames()]).toEqual([
      ['Hero', 'Oak', 'Moon'],
      'failed',
      ['Hero', 'Tree'],
    ]);
    writes.mockRestore();
    await one.save.retry();
    expect([one.state.kind, await savedNames()]).toEqual(['clean', ['Hero', 'Oak', 'Moon']]);
    expect([await row(0), await row(1)]).toEqual(['0101', '010200000000']);
  });

  it('saves every drawing that could not be saved into what another tab saved since', async () => {
    vi.stubGlobal('BroadcastChannel', undefined);
    const { one, two, writes } = await failedHero();
    await one.open(TREE);
    one.draw(TREE, 0);
    writes.mockClear();
    one.save.leave();
    await vi.waitFor(() => expect(writes).toHaveBeenCalled());
    await one.settled('failed');
    writes.mockRestore();
    await two.save.change(rename(HERO, 'Knight'));
    expect([await row(0), await row(1)]).toEqual(['0100', '000200000000']);
    await one.save.retry();
    await one.settled('clean');
    expect([await row(0), await row(1), await savedNames()]).toEqual(['0101', '010200000000', ['Knight', 'Tree']]);
  });

  it('opens an image, and changes the list, only in the latest saved state', async () => {
    vi.stubGlobal('BroadcastChannel', undefined);
    const [one, two] = [await savedTown(), await openTab()];
    await two.save.change(rename(TREE, 'Oak'));
    const { get } = IDBObjectStore.prototype;
    const reads = vi.spyOn(IDBObjectStore.prototype, 'get').mockImplementation(function (this: IDBObjectStore, key) {
      if (key === 'latest') throw new Error('Storage is busy');
      return get.call(this, key);
    });
    expect(await one.open(HERO)).toBe('behind');
    expect(one.state).toEqual({ kind: 'failed', reason: 'Storage is busy' });
    one.save.leave();
    await expect(one.save.change(addMoon)).rejects.toThrow('Storage is busy');
    expect(one.names).toEqual(['Hero', 'Tree']);
    reads.mockRestore();
    await one.save.retry();
    expect([one.state.kind, one.names]).toEqual(['clean', ['Hero', 'Oak']]);
    expect(await one.open(HERO)).toBe('open');
  });

  it('replaces the project although an image could not be saved, and saves the new one on Retry', async () => {
    const one = await savedTown();
    await one.open(HERO);
    one.draw(HERO, 1);
    const writes = failWrites();
    one.save.leave();
    await one.settled('failed');
    await one.save.replace(projectWithImage('Next', 1, 1, PALETTE));
    await one.settled('failed');
    await one.save.replace(projectWithImage('Later', 1, 1, PALETTE));
    await one.settled('failed');
    writes.mockRestore();
    await one.save.retry();
    await one.settled('clean');
    expect((await record()).name).toBe('Later');
  });

  it('replaces what another tab saved in between without a word', async () => {
    vi.stubGlobal('BroadcastChannel', undefined);
    const [one, two] = [await savedTown(), await openTab()];
    await two.save.change(rename(HERO, 'Knight'));
    await one.save.replace(projectWithImage('Next', 1, 1, PALETTE));
    await one.settled('clean');
    expect([one.editor.name(), (await record()).name]).toEqual(['Next', 'Next']);
  });

  it('deletes an image that was left just before', async () => {
    const one = await savedTown();
    await one.open(TREE);
    one.draw(TREE, 0);
    one.save.leave();
    await one.save.change((editor) => editor.deleteItem(TREE));
    expect([one.names, one.state.kind]).toEqual([['Hero'], 'clean']);
  });
});

describe('REQ-011 a merging save takes several tasks', () => {
  it('saves what is drawn in between with the next save', async () => {
    const { one } = await editTheTownInTwoTabs();
    const { openWith } = WasmEditor.prototype;
    vi.spyOn(WasmEditor.prototype, 'openWith').mockImplementationOnce(function (this: WasmEditor, ...args) {
      const opened = openWith.apply(this, args);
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
      if (step === 'open') vi.spyOn(WasmEditor.prototype, 'openWith').mockImplementationOnce(stop);
      if (step === 'write') {
        const { openWith } = WasmEditor.prototype;
        vi.spyOn(WasmEditor.prototype, 'openWith').mockImplementationOnce(function (this: WasmEditor, ...args) {
          return Object.assign(openWith.apply(this, args), { json: stop });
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
  ['refuse', { request: () => Promise.reject(new Error('No')) }],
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
});
