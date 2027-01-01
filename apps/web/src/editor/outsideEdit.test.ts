// @vitest-environment jsdom
import { locks } from 'node:worker_threads';

import { IDBFactory, IDBObjectStore } from 'fake-indexeddb';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { WasmEditor } from './core';
import { closeTabs, failWrites, openTab } from './tabsForTests';
import { HERO, revisionOf, TOWN, TOWN_PROJECT, TOWN_WITH_MAP, TREE, VILLAGE } from './townForTests';

const [BODY] = TOWN[0].layers.map(({ id }) => id);
const [GROUND] = JSON.parse(TOWN_WITH_MAP).maps[0].layers.map(({ id }: { id: string }) => id);
const DOT = { layer: BODY, x: 1, y: 0, rows: ['01'] };
const OAK = { image: TREE, name: 'Oak' };

type Tab = Awaited<ReturnType<typeof openTab>>;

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

async function town() {
  const tab = await openTab();
  await tab.save.replace(WasmEditor.openJson(new TextEncoder().encode(TOWN_WITH_MAP)));
  await tab.settled('clean');
  return tab;
}

async function saved() {
  const tab = await openTab();
  return JSON.parse(new TextDecoder().decode(tab.editor.json()));
}

function stateOf({ editor, state, names }: Tab) {
  return [revisionOf(editor), editor.canUndo(), state.kind, names, editor.json()];
}

describe('REQ-014 and REQ-028 an edit from outside', () => {
  it('changes the image that is open, and is saved with what is drawn there', async () => {
    const tab = await town();
    await tab.open(HERO);
    const revision = revisionOf(tab.editor);
    const { isError, answer } = await tab.edit('set_pixels', DOT);
    expect([isError, answer.can_undo, answer.revision === revision, tab.state.kind]).toEqual([
      false,
      true,
      false,
      'dirty',
    ]);
    tab.draw(HERO, 0, 0);
    await tab.flushed();
    expect((await saved()).images[0].frames[0].cels[0].pixels).toBe('0001');
  });

  it('changes the map that is open, beside the image that another tab draws', async () => {
    const [one, two] = [await town(), await openTab()];
    await one.open(VILLAGE);
    await two.open(TREE);
    two.draw(TREE, 0);
    expect((await one.edit('set_tiles', { layer: GROUND, x: 2, y: 0, rows: [[1]] })).isError).toBe(false);
    await Promise.all([one.flushed(), two.flushed()]);
    const { images, maps } = await saved();
    expect([maps[0].cells[0].rows[0], images[1].frames[0].cels[0].pixels]).toEqual([[8, 1, 1], '010200000000']);
  });

  it('changes the list in its latest saved state, and is answered once it is saved', async () => {
    const [one, two] = [await town(), await openTab()];
    expect((await one.edit('rename_image', OAK)).isError).toBe(false);
    expect([one.state.kind, (await saved()).images[1].name]).toEqual(['clean', 'Oak']);
    await vi.waitFor(() => expect(two.names).toEqual(['Hero', 'Oak']));
    vi.stubGlobal('BroadcastChannel', undefined);
    const three = await openTab();
    await two.save.change((editor) => editor.renameItem(HERO, 'Knight'));
    expect(three.names).toEqual(['Hero', 'Oak']);
    expect((await three.edit('rename_image', { ...OAK, name: 'Elm' })).answer.error).toBe('RevisionConflict');
    expect(three.names).toEqual(['Knight', 'Oak']);
    expect((await three.edit('rename_image', { ...OAK, name: 'Elm' })).isError).toBe(false);
    expect((await saved()).images.map(({ name }: { name: string }) => name)).toEqual(['Knight', 'Elm']);
  });

  it.each([
    ['another image', HERO, 'rename_image', OAK, 'NotOpenInPage'],
    ['the contents of an image from the list', undefined, 'set_pixels', DOT, 'NotOpenInPage'],
    ['a deletion', undefined, 'delete_image', { image: TREE }, 'NotOpenInPage'],
    ['an undo with nothing to undo', HERO, 'undo', {}, 'HistoryEmpty'],
  ])('is refused for %s, and changes nothing', async (_what, item, tool, args, error) => {
    const tab = await town();
    if (item) await tab.open(item);
    const before = stateOf(tab);
    expect(await tab.edit(tool, args)).toMatchObject({ isError: true, answer: { error } });
    expect(stateOf(tab)).toEqual(before);
  });

  it('is refused while a stroke is drawn, which goes on', async () => {
    const tab = await town();
    await tab.open(HERO);
    tab.editor.begin(HERO, 0, 0, 'pencil', [1, 0], 1);
    const before = stateOf(tab);
    for (const [tool, args] of [
      ['set_pixels', DOT],
      ['undo', {}],
    ] as const)
      expect((await tab.edit(tool, args)).answer.error).toBe('PreviewActive');
    expect(stateOf(tab)).toEqual(before);
    tab.editor.commit();
    expect(tab.editor.pick(HERO, 0, 1, 0)).toBe(1);
  });

  it('REQ-004 and REQ-020 is refused while pasted tiles float on the map, which stay as they are', async () => {
    const tab = await town();
    await tab.open(VILLAGE);
    for (const x of [1, 2]) await tab.edit('set_tiles', { layer: GROUND, x, y: 0, rows: [[2]] });
    await tab.edit('undo', {});
    tab.editor.selection(VILLAGE, undefined, 0, 'copy', [0, 0, 1, 1]);
    tab.editor.paste(VILLAGE, undefined, 0, 2, 1);
    const floating = () => [tab.editor.isFloating(), tab.editor.bounds(), tab.editor.canRedo(), ...stateOf(tab)];
    const before = floating();
    expect(before.slice(0, 3)).toEqual([true, new Int32Array([2, 1, 1, 1]), true]);
    for (const [tool, args] of [
      ['set_tiles', { layer: GROUND, x: 0, y: 0, rows: [[1]] }],
      ['undo', {}],
      ['redo', {}],
    ] as const)
      expect((await tab.edit(tool, args)).answer.error, tool).toBe('PreviewActive');
    expect(floating()).toEqual(before);
    tab.editor.commit();
    await tab.flushed();
    expect((await saved()).maps[0].cells[0].rows).toEqual([
      [8, 2, 0],
      [0, 6, 8],
    ]);
  });

  it('is refused while the page waits for the image that another tab has, and works once it is open', async () => {
    const [one, two] = [await town(), await openTab()];
    await one.open(HERO);
    const onWait = vi.fn();
    const opening = two.open(HERO, onWait);
    await vi.waitFor(() => expect(onWait).toHaveBeenCalledOnce());
    const before = stateOf(two);
    for (const [tool, args] of [
      ['set_pixels', DOT],
      ['rename_image', OAK],
    ] as const)
      expect((await two.edit(tool, args)).answer.error).toBe('NotOpenInPage');
    expect(stateOf(two)).toEqual(before);
    one.save.leave();
    expect(await opening).toBe('open');
    expect((await two.edit('set_pixels', DOT)).isError).toBe(false);
  });

  it.each(['set_pixels', 'rename_image'])(
    'keeps %s whole or refuses it when the page is left or opened at that moment',
    async (tool) => {
      const tab = await town();
      const isContents = tool === 'set_pixels';
      if (isContents) await tab.open(HERO);
      const answering = tab.edit(tool, isContents ? DOT : OAK);
      if (isContents) tab.save.leave();
      const opening = isContents ? undefined : tab.open(HERO);
      const { answer } = await answering;
      await opening;
      expect(answer.error).toBe(isContents ? undefined : 'NotOpenInPage');
      await tab.flushed();
      const { images } = await saved();
      expect([images[0].frames[0].cels[0].pixels, images[1].name]).toEqual([isContents ? '0101' : '0100', 'Tree']);
      expect(tab.editor.canUndo()).toBe(false);
    },
  );

  it('tells that it was applied although an image is opened while it is saved', async () => {
    const tab = await town();
    const put = IDBObjectStore.prototype.put;
    let opening: Promise<unknown> | undefined;
    vi.spyOn(IDBObjectStore.prototype, 'put').mockImplementation(function (this: IDBObjectStore, ...args) {
      opening ??= tab.open(HERO);
      return put.apply(this, args);
    });
    expect((await tab.edit('rename_image', OAK)).isError).toBe(false);
    expect(await opening).toBe('open');
    expect((await saved()).images[1].name).toBe('Oak');
  });

  it('waits for a change to the list that began before it', async () => {
    const tab = await town();
    const revision = revisionOf(tab.editor);
    const change = tab.save.change((editor) => editor.renameItem(HERO, 'Knight'));
    expect((await tab.edit('rename_image', OAK, revision)).answer.error).toBe('RevisionConflict');
    await change;
    expect(tab.names).toEqual(['Knight', 'Tree']);
  });

  it('changes nothing when its caller has gone before its turn comes', async () => {
    const tab = await town();
    const caller = new AbortController();
    const changing = tab.save.change((editor) => editor.renameItem(HERO, 'Knight'));
    const input = JSON.stringify({ ...OAK, expected_revision: revisionOf(tab.editor) });
    const answering = tab.save.edit('rename_image', input, caller.signal);
    caller.abort(new Error('Disconnected'));
    await expect(answering).rejects.toThrow('Disconnected');
    await changing;
    expect(tab.names).toEqual(['Knight', 'Tree']);
    expect((await tab.edit('rename_image', OAK)).isError).toBe(false);
  });

  it('is refused without a project, and while another takes its place', async () => {
    const empty = await openTab();
    const call = ['rename_project', '{"name":"City","expected_revision":"0"}'] as const;
    const [isError, text] = await empty.save.edit(...call);
    expect([isError, JSON.parse(text).error]).toEqual([true, 'NoProject']);
    const tab = await town();
    const revision = revisionOf(tab.editor);
    const change = tab.save.change(() => {});
    const replacing = tab.save.replace(WasmEditor.openJson(new TextEncoder().encode(TOWN_PROJECT)));
    const answers = [tab.edit('rename_project', { name: 'City' }, revision)];
    await change;
    answers.push(tab.edit('rename_project', { name: 'City' }, revision));
    await replacing;
    expect((await Promise.all(answers)).map(({ answer }) => answer.error)).toEqual(['NoProject', 'RevisionConflict']);
    expect((await saved()).name).toBe('Town');
  });

  it('stays in the page when it cannot be saved, and changes nothing when the latest list cannot be read', async () => {
    const tab = await town();
    const writes = failWrites();
    expect((await tab.edit('rename_image', OAK)).isError).toBe(false);
    expect([tab.state.kind, tab.names]).toEqual(['failed', ['Hero', 'Oak']]);
    writes.mockRestore();
    await tab.save.retry();
    expect((await saved()).images[1].name).toBe('Oak');
    vi.spyOn(indexedDB, 'open').mockImplementation(() => {
      throw new Error('Storage is busy');
    });
    const before = tab.editor.json();
    await expect(tab.edit('rename_image', { ...OAK, name: 'Elm' })).rejects.toThrow('Storage is busy');
    expect(tab.editor.json()).toEqual(before);
  });

  it.each(['unavailable', 'recovery'])(
    'is refused for the list while the storage is %s, which leaves changes made here possible',
    async (kind) => {
      if (kind === 'recovery') {
        const put = IDBObjectStore.prototype.put;
        const corrupts = vi.spyOn(IDBObjectStore.prototype, 'put').mockImplementation(function (
          this: IDBObjectStore,
          value,
          key,
        ) {
          return put.call(this, key === 'latest' ? new TextEncoder().encode('{bad') : value, key);
        });
        await town();
        corrupts.mockRestore();
      } else
        vi.spyOn(indexedDB, 'open').mockImplementation(() => {
          throw new Error('Storage is blocked');
        });
      const tab = await openTab();
      await tab.save.replace(WasmEditor.openJson(new TextEncoder().encode(TOWN_WITH_MAP)));
      const before = stateOf(tab);
      expect(tab.state.kind).toBe(kind);
      await expect(tab.edit('rename_image', OAK)).rejects.toThrow(tab.state.reason);
      expect(stateOf(tab)).toEqual(before);
      await tab.save.change((editor) => editor.renameItem(TREE, 'Oak'));
      expect([tab.names, tab.state.kind]).toEqual([['Hero', 'Oak'], kind]);
    },
  );
});
