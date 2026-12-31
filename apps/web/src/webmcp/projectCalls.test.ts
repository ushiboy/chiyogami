// @vitest-environment jsdom
import { locks } from 'node:worker_threads';

import { IDBFactory, IDBObjectStore } from 'fake-indexeddb';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { WasmEditor } from '../editor/core';
import { closeTabs, failWrites, openTab } from '../editor/tabsForTests';
import { HERO, revisionOf, TOWN_PROJECT, TOWN_WITH_MAP, TREE } from '../editor/townForTests';
import { bridgeTools } from './tools';

const MOON = nameless('Moon');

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

function nameless(name: string) {
  return JSON.stringify({
    ...JSON.parse(TOWN_PROJECT),
    id: '00000000-0000-4000-8000-0000000000ff',
    name,
    images: [],
  });
}

function opened(json: string) {
  return WasmEditor.openJson(new TextEncoder().encode(json));
}

function jsonOf(editor: WasmEditor) {
  return new TextDecoder().decode(editor.json());
}

async function town() {
  const tab = await openTab();
  await tab.save.replace(opened(TOWN_WITH_MAP));
  await tab.settled('clean');
  return tab;
}

async function call(tab: Tab, name: string, input: object, signal = new AbortController().signal) {
  const run = bridgeTools(() => (tab.save.projectId ? tab.editor : null), tab.save);
  const { content, isError } = await run(name, JSON.stringify(input), signal);
  return { isError, answer: JSON.parse(content[0].text ?? ''), text: content[0].text };
}

function replace(tab: Tab, expected?: string, signal?: AbortSignal) {
  return call(tab, 'replace_project', { project: MOON, expected_revision: expected }, signal);
}

function stateOf({ editor, state }: Tab) {
  return [revisionOf(editor), editor.canUndo(), state.kind, jsonOf(editor)];
}

function abortAfterReading(key: string, caller: AbortController) {
  const get = IDBObjectStore.prototype.get;
  return vi.spyOn(IDBObjectStore.prototype, 'get').mockImplementation(function (this: IDBObjectStore, asked) {
    const request = get.call(this, asked);
    if (asked === key) request.addEventListener('success', () => caller.abort(new Error('Disconnected')));
    return request;
  });
}

async function savedName() {
  return (await openTab()).editor.name();
}

describe('REQ-012 and REQ-028 the project given to chiyogami-mcp', () => {
  it('is the one on the page at that revision, also while an image is open, without what is being drawn', async () => {
    const tab = await town();
    expect((await call(tab, 'give_project', { expected_revision: revisionOf(tab.editor) })).text).toBe(
      jsonOf(tab.editor),
    );
    await tab.open(HERO);
    tab.draw(HERO, 1);
    const committed = jsonOf(tab.editor);
    tab.editor.begin(HERO, 0, 0, 'pencil', [0, 0], 0);
    const given = await call(tab, 'give_project', { expected_revision: revisionOf(tab.editor) });
    expect([given.isError, given.text]).toEqual([false, committed]);
    tab.editor.commit();
    expect(jsonOf(tab.editor)).not.toBe(committed);
  });

  it('is refused at another revision, which it tells, and without a project', async () => {
    const empty = await openTab();
    expect(await call(empty, 'give_project', { expected_revision: '1-2' })).toMatchObject({
      isError: true,
      answer: { error: 'NoProject' },
    });
    const tab = await town();
    expect(await call(tab, 'give_project', { expected_revision: '1-2' })).toMatchObject({
      isError: true,
      answer: { error: 'RevisionConflict', revision: revisionOf(tab.editor) },
    });
  });
});

describe('REQ-028 the project given to chiyogami-mcp while other tabs save theirs', () => {
  it('is the one saved last, though no message told of it', async () => {
    vi.stubGlobal('BroadcastChannel', undefined);
    const [tab, other] = [await town(), await openTab()];
    const before = revisionOf(tab.editor);
    await other.save.change((editor) => editor.renameItem(TREE, 'Oak'));
    const refused = await call(tab, 'give_project', { expected_revision: before });
    expect([refused.isError, refused.answer.error]).toEqual([true, 'RevisionConflict']);
    expect(refused.answer.revision).not.toBe(before);
    const given = await call(tab, 'give_project', { expected_revision: refused.answer.revision });
    expect([given.isError, given.answer.images.map(({ name }: { name: string }) => name)]).toEqual([
      false,
      ['Hero', 'Oak'],
    ]);
  });

  it('is not given while the one saved last cannot be read, but is while nothing can be saved', async () => {
    const tab = await town();
    const expected = { expected_revision: revisionOf(tab.editor) };
    const reads = vi.spyOn(indexedDB, 'open').mockImplementation(() => {
      throw new Error('Storage is busy');
    });
    await expect(call(tab, 'give_project', expected)).rejects.toThrow('Storage is busy');
    reads.mockRestore();
    expect((await call(tab, 'give_project', expected)).text).toBe(jsonOf(tab.editor));
    vi.spyOn(indexedDB, 'open').mockImplementation(() => {
      throw new Error('Storage is blocked');
    });
    const unsaved = await openTab();
    await unsaved.save.replace(opened(TOWN_WITH_MAP));
    expect(unsaved.state.kind).toBe('unavailable');
    const given = await call(unsaved, 'give_project', { expected_revision: revisionOf(unsaved.editor) });
    expect(given.text).toBe(jsonOf(unsaved.editor));
  });
});

describe('REQ-028 the arguments of the calls that only chiyogami-mcp makes', () => {
  it.each([
    ['give_project', {}],
    ['give_project', null],
    ['give_project', []],
    ['give_project', 'text'],
    ['give_project', { expected_revison: '1-2' }],
    ['give_project', { expected_revision: 1 }],
    ['give_project', { expected_revision: '1-2', image: HERO }],
    ['replace_project', {}],
    ['replace_project', null],
    ['replace_project', [MOON]],
    ['replace_project', { project: JSON.parse(MOON) }],
    ['replace_project', { project: MOON, expected_revison: '1-2' }],
    ['replace_project', { project: MOON, expected_revision: null }],
    ['replace_project', { project: MOON, expected_revision: 1 }],
    ['replace_project', { project: MOON, expected_revision: '1-2', discard_changes: true }],
  ])('are refused before %s does anything with %j', async (name, input) => {
    const tab = await town();
    const before = stateOf(tab);
    const run = bridgeTools(() => tab.editor, tab.save);
    await expect(run(name, JSON.stringify(input), new AbortController().signal)).rejects.toThrow(
      `the arguments of ${name} are not as expected`,
    );
    expect([stateOf(tab), await savedName()]).toEqual([before, 'Town']);
  });
});

describe('REQ-012 and REQ-028 a project from chiyogami-mcp', () => {
  it('takes the place of the one at that revision, and is saved and shown in the other tabs', async () => {
    const [tab, other] = [await town(), await openTab()];
    const { isError, answer } = await replace(tab, revisionOf(tab.editor));
    expect([isError, answer.name, answer.revision, answer.can_undo]).toEqual([
      false,
      'Moon',
      revisionOf(tab.editor),
      false,
    ]);
    expect([tab.state.kind, await savedName()]).toEqual(['clean', 'Moon']);
    await vi.waitFor(() => expect(other.editor.name()).toBe('Moon'));
  });

  it('changes nothing at another revision, unless any may be lost', async () => {
    const tab = await town();
    const before = stateOf(tab);
    for (const revision of ['', '1-2'])
      expect(await replace(tab, revision)).toMatchObject({
        isError: true,
        answer: { error: 'RevisionConflict', revision: before[0] },
      });
    expect([stateOf(tab), await savedName()]).toEqual([before, 'Town']);
    expect((await replace(tab)).isError).toBe(false);
    expect(tab.editor.name()).toBe('Moon');
  });

  it('changes nothing when another tab saved the project since then', async () => {
    const [tab, other] = [await town(), await openTab()];
    vi.stubGlobal('BroadcastChannel', undefined);
    const behind = await openTab();
    const revision = revisionOf(behind.editor);
    await other.save.change((editor) => editor.renameItem(TREE, 'Oak'));
    expect((await replace(behind, revision)).answer.error).toBe('RevisionConflict');
    expect([behind.names, await savedName(), tab.editor.name()]).toEqual([['Hero', 'Oak'], 'Town', 'Town']);
  });

  it('is opened on the empty page, but not over a project that another tab has saved', async () => {
    const [one, two] = [await openTab(), await openTab()];
    vi.stubGlobal('BroadcastChannel', undefined);
    const three = await openTab();
    expect((await replace(one, '')).answer.name).toBe('Moon');
    expect([one.state.kind, await savedName()]).toEqual(['clean', 'Moon']);
    await vi.waitFor(() => expect(two.editor.name()).toBe('Moon'));
    await one.save.change((editor) => editor.renameProject('Full Moon'));
    const { answer } = await replace(three);
    expect([answer.error, answer.revision, three.editor.name(), await savedName()]).toEqual([
      'RevisionConflict',
      revisionOf(three.editor),
      'Full Moon',
      'Full Moon',
    ]);
  });

  it('is refused while an image is open, waited for or opened at that moment, which goes on', async () => {
    const [one, two] = [await town(), await openTab()];
    await one.open(HERO);
    one.draw(HERO, 1);
    const onWait = vi.fn();
    const opening = two.open(HERO, onWait);
    await vi.waitFor(() => expect(onWait).toHaveBeenCalledOnce());
    for (const tab of [one, two]) {
      const before = stateOf(tab);
      expect((await replace(tab)).answer).toMatchObject({
        error: 'NotOpenInPage',
        message: expect.stringMatching(/go back to the list/),
      });
      expect(stateOf(tab)).toEqual(before);
    }
    one.save.leave();
    expect(await opening).toBe('open');
    two.save.leave();
    await two.flushed();
    const answering = replace(two);
    const reopening = two.open(TREE);
    expect((await answering).answer.error).toBe('NotOpenInPage');
    expect([await reopening, two.editor.name()]).toEqual(['open', 'Town']);
  });

  it('changes nothing when its caller has gone before its turn comes', async () => {
    const tab = await town();
    const caller = new AbortController();
    const changing = tab.save.change((editor) => editor.renameItem(HERO, 'Knight'));
    const answering = replace(tab, undefined, caller.signal);
    caller.abort(new Error('Disconnected'));
    await expect(answering).rejects.toThrow('Disconnected');
    await changing;
    expect(tab.names).toEqual(['Knight', 'Tree']);
  });

  it('changes nothing when its caller goes while the saved project is read, with a project or on the empty page', async () => {
    for (const start of [openTab, town]) {
      const tab = await start();
      const before = tab.save.projectId;
      const caller = new AbortController();
      const reads = abortAfterReading('serial', caller);
      await expect(replace(tab, undefined, caller.signal)).rejects.toThrow('Disconnected');
      reads.mockRestore();
      expect([tab.save.projectId, tab.state.kind]).toEqual([before, 'clean']);
      expect((await openTab()).save.projectId).toBe(before);
    }
  });

  it('refuses the changes of the project it replaced that still wait for their turn', async () => {
    const tab = await town();
    const answering = replace(tab);
    const waiting = [
      tab.save.change((editor) => editor.addImage('House', 1, 1, new Uint8Array(4))),
      tab.save.replace(opened(TOWN_WITH_MAP)),
    ];
    const refusal = 'another project was saved in the place of this one';
    const outcomes = await Promise.allSettled(waiting);
    expect(outcomes.map((outcome) => outcome.status === 'rejected' && outcome.reason.message)).toEqual([
      refusal,
      refusal,
    ]);
    expect([(await answering).isError, tab.names, await savedName()]).toEqual([false, [], 'Moon']);
  });

  it('stays in the page when it cannot be saved, and changes nothing when the saved one cannot be read', async () => {
    const tab = await town();
    const reads = vi.spyOn(indexedDB, 'open').mockImplementation(() => {
      throw new Error('Storage is busy');
    });
    const before = jsonOf(tab.editor);
    await expect(replace(tab)).rejects.toThrow('Storage is busy');
    expect(jsonOf(tab.editor)).toBe(before);
    reads.mockRestore();
    const writes = failWrites();
    expect((await replace(tab)).isError).toBe(false);
    expect([tab.state.kind, tab.editor.name()]).toEqual(['failed', 'Moon']);
    writes.mockRestore();
    await tab.save.retry();
    expect(await savedName()).toBe('Moon');
  });

  it.each(['unavailable', 'recovery'])(
    'is refused while the storage is %s, with a project or without',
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
      expect(tab.state.kind).toBe(kind);
      await expect(replace(tab)).rejects.toThrow(tab.state.reason);
      expect(tab.save.projectId).toBeUndefined();
      await tab.save.replace(opened(TOWN_WITH_MAP));
      const before = stateOf(tab);
      await expect(replace(tab)).rejects.toThrow(tab.state.reason);
      expect(stateOf(tab)).toEqual(before);
    },
  );
});
