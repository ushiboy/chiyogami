import { messageOf } from '../bridge/connectBridge';
import { WasmEditor } from './core';

const IDLE_MS = 500;
const MAX_WAIT_MS = 5000;
export type SaveState =
  | { kind: 'empty' | 'dirty' | 'saving' }
  | { kind: 'saved'; revision: bigint }
  | { kind: 'failed'; reason: string }
  | { kind: 'unavailable'; reason: string; dirty: boolean }
  | { kind: 'recovery'; reason: string; raw: unknown; dirty: boolean };

export class Autosave {
  private readonly notify: (state: SaveState) => void;
  private editor?: WasmEditor;
  private writing = false;
  private revision = 0n;
  private idle?: number;
  private deadline?: number;
  private state: SaveState = { kind: 'empty' };
  private readonly listeners = new AbortController();
  constructor(notify: (state: SaveState) => void) {
    this.notify = notify;
    const { signal } = this.listeners;
    window.addEventListener('pagehide', this.flush, { signal });
    document.addEventListener(
      'visibilitychange',
      () => {
        if (document.visibilityState === 'hidden') void this.flush();
      },
      { signal },
    );
  }
  private warn = (event: BeforeUnloadEvent) => {
    event.preventDefault();
    event.returnValue = true;
  };
  private publish(state: SaveState) {
    this.state = state;
    if (state.kind === 'empty' || state.kind === 'saved' || ('dirty' in state && !state.dirty))
      window.removeEventListener('beforeunload', this.warn);
    else window.addEventListener('beforeunload', this.warn);
    this.notify(state);
  }
  retry = async () => {
    if (this.writing) return;
    if (this.state.kind === 'unavailable') {
      this.writing = true;
      try {
        await this.restore();
      } finally {
        this.writing = false;
      }
    }
    await this.flush();
  };

  async restore() {
    let records: unknown[];
    try {
      records = await transaction('read');
    } catch (error) {
      if (!this.listeners.signal.aborted)
        this.publish({
          kind: 'unavailable',
          reason: messageOf(error),
          dirty: 'dirty' in this.state && this.state.dirty,
        });
      return;
    }
    if (this.listeners.signal.aborted) return;
    if (this.state.kind === 'unavailable') {
      const dirty = this.state.dirty;
      if (records.length)
        this.publish({
          kind: 'recovery',
          reason: 'Saved data found. Download it before continuing.',
          raw: records[0],
          dirty,
        });
      else this.publish({ kind: dirty ? 'dirty' : 'empty' });
      return;
    }
    if (!records.length) return;
    const bytes = records[0];
    try {
      if (!ArrayBuffer.isView(bytes) || Object.prototype.toString.call(bytes) !== '[object Uint8Array]')
        throw new Error('Invalid saved project');
      WasmEditor.checkJsonSize(bytes.byteLength);
      return WasmEditor.openJson(new Uint8Array(bytes.buffer, bytes.byteOffset, bytes.byteLength));
    } catch (error) {
      this.publish({ kind: 'recovery', reason: messageOf(error), raw: bytes, dirty: false });
    }
  }

  async discard() {
    if (this.state.kind !== 'recovery' || this.writing) return;
    this.writing = true;
    try {
      await transaction('delete');
      if (!this.editor) return;
      this.publish({ kind: this.state.dirty ? 'dirty' : 'empty' });
    } catch (error) {
      if (this.editor) this.publish({ ...this.state, reason: messageOf(error) });
    } finally {
      this.writing = false;
    }
    void this.flush();
  }

  attach(editor: WasmEditor, initial: 'empty' | 'replace' | 'saved') {
    this.clear();
    this.editor = editor;
    this.revision = editor.revision();
    if ('dirty' in this.state) {
      if (initial === 'replace') this.publish({ ...this.state, dirty: true });
      return;
    }
    if (initial === 'replace') {
      this.publish({ kind: 'dirty' });
      void this.flush();
    } else if (initial === 'saved') this.publish({ kind: 'saved', revision: this.revision });
    else this.publish({ kind: 'empty' });
  }

  changed = (revision: bigint) => {
    if (this.revision === revision) return;
    this.revision = revision;
    if ('dirty' in this.state) {
      this.publish({ ...this.state, dirty: true });
      return;
    }
    if (this.state.kind !== 'failed') this.publish({ kind: 'dirty' });
    if (!this.writing) this.schedule();
  };

  dispose() {
    this.listeners.abort();
    window.removeEventListener('beforeunload', this.warn);
    this.clear();
    this.editor = undefined;
  }
  private schedule() {
    if (this.state.kind !== 'failed') {
      window.clearTimeout(this.idle);
      this.idle = window.setTimeout(this.flush, IDLE_MS);
    }
    this.deadline ??= window.setTimeout(this.flush, MAX_WAIT_MS);
  }
  private clear() {
    window.clearTimeout(this.idle);
    window.clearTimeout(this.deadline);
    this.deadline = undefined;
  }
  private flush = async () => {
    const editor = this.editor;
    if (!editor || this.writing || (this.state.kind !== 'dirty' && this.state.kind !== 'failed')) return;
    this.writing = true;
    this.clear();
    const revision = this.revision;
    this.publish({ kind: 'saving' });
    try {
      await transaction(editor.json());
      if (editor === this.editor && revision === this.revision) this.publish({ kind: 'saved', revision });
    } catch (error) {
      if (editor === this.editor) {
        this.publish({ kind: 'failed', reason: messageOf(error) });
        if (revision !== this.revision) this.schedule();
        return;
      }
    } finally {
      this.writing = false;
    }
    if (editor !== this.editor || revision !== this.revision) void this.flush();
  };
}

function transaction(data: Uint8Array | 'read' | 'delete') {
  return new Promise<unknown[]>((resolve, reject) => {
    const request = indexedDB.open('chiyogami:' + location.pathname.replace(/\/(?:index\.html)?$/u, ''));
    request.addEventListener('upgradeneeded', () => request.result.createObjectStore('projects'));
    request.addEventListener('error', () => reject(request.error));
    request.addEventListener('success', () => {
      const db = request.result;
      try {
        const tx = db.transaction('projects', data === 'read' ? 'readonly' : 'readwrite');
        const store = tx.objectStore('projects');
        const read = data === 'read' ? store.getAll('latest', 1) : undefined;
        tx.addEventListener('complete', () => resolve(read?.result ?? []));
        tx.addEventListener('abort', () => reject(tx.error ?? new Error('Transaction aborted')));
        if (data === 'delete') store.delete('latest');
        else if (data !== 'read') store.put(data, 'latest');
      } catch (error) {
        reject(error);
      } finally {
        db.close();
      }
    });
  });
}
