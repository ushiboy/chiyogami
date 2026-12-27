// @vitest-environment jsdom
import { IDBFactory, IDBObjectStore } from 'fake-indexeddb';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';

import { Autosave, type SaveState } from './autosave';
import { WasmEditor } from './core';

const palette = new Uint8Array([0, 0, 0, 0, 1, 2, 3, 255]);
let editor: WasmEditor;
let save: Autosave;
let status: SaveState = { kind: 'clean' };
const quiet = { onState: (state: SaveState) => (status = state), onProject: () => {}, onNotice: () => {} };
beforeEach(() => {
  vi.stubGlobal('indexedDB', new IDBFactory());
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'Date'] });
  editor = new WasmEditor('Test', 2, 1, palette);
  status = { kind: 'clean' };
  save = new Autosave(quiet);
  save.attach(editor);
});
afterEach(() => {
  save?.dispose();
  editor.free();
  vi.useRealTimers();
  vi.unstubAllGlobals();
  vi.unstubAllEnvs();
  vi.restoreAllMocks();
});
function edit() {
  const [image] = editor.images();
  editor.layer(image, 0, 'lock');
  save.changed(editor.revision(), image);
}
function countSaves() {
  const puts = vi.spyOn(IDBObjectStore.prototype, 'put');
  return () => puts.mock.calls.filter(([, key]) => key === 'latest').length;
}
async function savedJson() {
  const restored = await save.restore();
  try {
    return restored?.json();
  } finally {
    restored?.free();
  }
}
it('REQ-011 waits for 500 ms idle or 5 seconds of continuous commits and ignores unchanged revisions', async () => {
  const saves = countSaves();
  save.changed(0n, editor.images()[0]);
  vi.advanceTimersByTime(5000);
  expect(status.kind).toBe('clean');
  edit();
  vi.advanceTimersByTime(499);
  expect(status.kind).toBe('dirty');
  vi.advanceTimersByTime(1);
  expect(status.kind).toBe('saving');
  await vi.waitFor(() => expect(status.kind).toBe('clean'));
  for (let i = 0; i < 12; i++) {
    edit();
    vi.advanceTimersByTime(400);
  }
  edit();
  vi.advanceTimersByTime(199);
  expect([status.kind, saves()]).toEqual(['dirty', 1]);
  vi.advanceTimersByTime(1);
  expect(status.kind).toBe('saving');
  await vi.waitFor(() => expect([status, editor.revision()]).toEqual([{ kind: 'clean' }, 14n]));
  expect(saves()).toBe(2);
  expect(await savedJson()).toEqual(editor.json());
});

it('REQ-011 serializes the next edit after transaction completion and replaces the project after a late abort', async () => {
  const events: string[] = [];
  const put = IDBObjectStore.prototype.put;
  vi.spyOn(IDBObjectStore.prototype, 'put').mockImplementation(function (this: IDBObjectStore, ...args) {
    const request = put.apply(this, args);
    if (args[1] !== 'latest') return request;
    events.push('put');
    const first = events.length === 1;
    this.transaction.addEventListener('complete', () => events.push('complete'));
    request.onsuccess = () => {
      if (first) {
        edit();
        events.push(status.kind);
        vi.advanceTimersByTime(500);
      } else if (events.length === 4) {
        const old = editor;
        editor = new WasmEditor('Replacement', 1, 1, palette);
        void save.replace(editor).then(() => old.free());
        this.transaction.abort();
        events.push('abort');
      }
    };
    return request;
  });
  edit();
  vi.advanceTimersByTime(500);
  await vi.waitFor(() => expect(events).toEqual(['put', 'dirty', 'complete', 'put', 'abort', 'put', 'complete']));
  expect([status, editor.revision()]).toEqual([{ kind: 'clean' }, 0n]);
  expect(await savedJson()).toEqual(editor.json());
});

function warned() {
  return !window.dispatchEvent(new Event('beforeunload', { cancelable: true }));
}
it('REQ-011 flushes hidden or pagehide edits, warns only while unsaved and retries an aborted put', async () => {
  const put = IDBObjectStore.prototype.put;
  const saves = countSaves();
  vi.mocked(IDBObjectStore.prototype.put).mockImplementationOnce(function (this: IDBObjectStore, ...args) {
    const request = put.apply(this, args);
    request.onsuccess = () => this.transaction.abort();
    return request;
  });
  expect(warned()).toBe(false);
  edit();
  expect(warned()).toBe(true);
  vi.spyOn(document, 'visibilityState', 'get').mockReturnValue('hidden');
  document.dispatchEvent(new Event('visibilitychange'));
  expect(status.kind).toBe('saving');
  expect(warned()).toBe(true);
  await vi.waitFor(() => expect(status.kind).toBe('failed'));
  vi.advanceTimersByTime(60000);
  expect(saves()).toBe(1);
  expect(warned()).toBe(true);
  save.retry();
  await vi.waitFor(() => expect(status.kind).toBe('clean'));
  expect(warned()).toBe(false);
  edit();
  window.dispatchEvent(new Event('pagehide'));
  expect(status.kind).toBe('saving');
  await vi.waitFor(() => expect(status.kind).toBe('clean'));
  edit();
  save.dispose();
  vi.advanceTimersByTime(5000);
  expect(warned()).toBe(false);
  expect(saves()).toBe(3);
});

it('REQ-011 and REQ-026 keep one save per deployment path whatever page is open', async () => {
  const original = location.href;
  try {
    vi.stubEnv('BASE_URL', '/one/');
    edit();
    vi.advanceTimersByTime(500);
    await vi.waitFor(() => expect(status.kind).toBe('clean'));
    history.replaceState(null, '', '/one/images/a?tab=1');
    const same = await save.restore();
    try {
      expect(same?.name()).toBe('Test');
    } finally {
      same?.free();
    }
    vi.stubEnv('BASE_URL', '/');
    const other = await save.restore();
    try {
      expect(other).toBeUndefined();
    } finally {
      other?.free();
    }
    const names = (await indexedDB.databases()).map(({ name }) => name);
    expect(names.toSorted()).toEqual(['chiyogami:', 'chiyogami:/one']);
  } finally {
    history.replaceState(null, '', original);
  }
});

it('REQ-011 rate limits further edits after quota failure and reopens after a database version change', async () => {
  const saves = countSaves();
  vi.mocked(IDBObjectStore.prototype.put).mockImplementationOnce(() => {
    throw new Error('Quota');
  });
  edit();
  vi.advanceTimersByTime(500);
  await vi.waitFor(() => expect(status.kind).toBe('failed'));
  edit();
  expect(status).toEqual({ kind: 'failed', reason: 'Quota' });
  vi.advanceTimersByTime(4999);
  expect(saves()).toBe(1);
  vi.advanceTimersByTime(1);
  await vi.waitFor(() => expect(status.kind).toBe('clean'));
  const [db] = await indexedDB.databases();
  await new Promise<void>((resolve, reject) => {
    const request = indexedDB.open(db.name ?? '', 2);
    request.addEventListener('error', () => reject(request.error));
    request.addEventListener('success', () => {
      request.result.close();
      resolve();
    });
  });
  edit();
  vi.advanceTimersByTime(500);
  await vi.waitFor(() => expect([status, editor.revision()]).toEqual([{ kind: 'clean' }, 3n]));
  expect(await savedJson()).toEqual(editor.json());
  expect(saves()).toBe(3);
});

it('REQ-011 saves a second replacement made while the first is being written', async () => {
  const put = IDBObjectStore.prototype.put;
  vi.spyOn(IDBObjectStore.prototype, 'put').mockImplementationOnce(function (this: IDBObjectStore, ...args) {
    const request = put.apply(this, args);
    request.addEventListener('success', () => {
      const previous = editor;
      editor = new WasmEditor('Later', 1, 1, palette);
      void save.replace(editor).then(() => previous.free());
    });
    return request;
  });
  await save.replace(editor);
  await vi.waitFor(() => expect([status, editor.name()]).toEqual([{ kind: 'clean' }, 'Later']));
  expect(await savedJson()).toEqual(editor.json());
});

it('REQ-011 does not retry immediately when an edit overlaps a failing transaction', async () => {
  const put = IDBObjectStore.prototype.put;
  vi.spyOn(IDBObjectStore.prototype, 'put').mockImplementationOnce(function (this: IDBObjectStore, ...args) {
    const request = put.apply(this, args);
    request.addEventListener('success', () => {
      edit();
      this.transaction.abort();
    });
    return request;
  });
  edit();
  vi.advanceTimersByTime(500);
  await vi.waitFor(() => expect(status.kind).toBe('failed'));
  vi.advanceTimersByTime(4500);
  expect(status.kind).toBe('failed');
  vi.advanceTimersByTime(500);
  await vi.waitFor(() => expect([status, editor.revision()]).toEqual([{ kind: 'clean' }, 2n]));
  expect(await savedJson()).toEqual(editor.json());
});

it.each(['edit', 'replacement'])(
  'REQ-011 reports a database that fails to open and saves an %s on Retry',
  async (kind) => {
    const open = indexedDB.open.bind(indexedDB);
    vi.spyOn(indexedDB, 'open').mockImplementationOnce((name) => {
      const request = open(name);
      request.addEventListener('upgradeneeded', () => queueMicrotask(() => request.transaction?.abort()));
      return request;
    });
    void save.restore();
    await vi.waitFor(() => expect(status.kind).toBe('unavailable'));
    expect(warned()).toBe(false);
    if (kind === 'edit') edit();
    else await save.replace(editor);
    expect(warned()).toBe(true);
    await save.retry();
    expect(status).toEqual({ kind: 'clean' });
    expect(await savedJson()).toEqual(editor.json());
  },
);
