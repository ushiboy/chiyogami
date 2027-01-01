import { deploymentKey } from '../deploymentKey';
import { messageOf } from '../messageOf';
import { itemIds, NO_PROJECT, WasmEditor } from './core';
import { lockItem } from './itemLock';

const IDLE_MS = 500;
const MAX_WAIT_MS = 5000;
const OPENING = JSON.stringify({
  error: 'NotOpenInPage',
  message: 'the page is opening an image or a map; wait until it is open, then call get_project and retry',
});
const LIST_ONLY = JSON.stringify({
  error: 'NotOpenInPage',
  message:
    'the page shows an image or a map, and only the list of them can give way to another project; ask the user to go back to the list, then retry',
});

export type Answer = ReturnType<WasmEditor['edit']>;

type SaveProblem =
  | { kind: 'failed' | 'unavailable'; reason: string }
  | { kind: 'recovery'; reason: string; raw: unknown };

export interface SaveState {
  isDirty: boolean;
  problem?: SaveProblem;
}

type Edit = (editor: WasmEditor) => void;

interface Step {
  isLatest: boolean;
  strokes: number;
  merged?: WasmEditor;
  refusal?: unknown;
}

interface Events {
  onState: (state: SaveState) => void;
  /** The open project is `editor` from now on, or its images or maps changed. */
  onProject: (editor: WasmEditor) => void;
  /** A call from outside changed the item being edited, or put `editor` in the place of the project. The page has to show it before it takes the next input. */
  onEdit: (editor: WasmEditor) => void;
}

/**
 * Keeps the open project and the one saved in this browser together, while other tabs do the same with theirs. The saved project has a serial number that
 * every save raises, so a different number means that another tab saved. The images and maps drawn on here are then put into the project as it was saved last, in
 * one transaction, and the open project takes in the rest, except while an image is being edited. An `item` is the ID of an image or a map.
 */
export class Autosave {
  private readonly events: Events;
  private readonly listeners = new AbortController();
  private readonly channel = newChannel();
  private readonly held = new Map<string, () => void>();
  private editor?: WasmEditor;
  private revision = 0n;
  private seen?: number;
  private readonly drawn = new Map<string, number>();
  private strokes = 0;
  private isListChanged = false;
  private isReplaced = false;
  private isDiscarding = false;
  private problem?: SaveProblem;
  private turn?: Promise<void>;
  private page?: { item: string; opening: AbortController; isEditing: boolean };
  private idle?: number;
  private deadline?: number;

  constructor(events: Events) {
    this.events = events;
    const { signal } = this.listeners;
    window.addEventListener('pagehide', this.flush, { signal });
    window.addEventListener('focus', this.flush, { signal });
    document.addEventListener('visibilitychange', this.flush, { signal });
    this.channel?.addEventListener('message', this.flush);
  }

  async restore() {
    const bytes = await this.look();
    if (bytes === undefined) return;
    try {
      return WasmEditor.openJson(checked(bytes));
    } catch (error) {
      this.problem = { kind: 'recovery', reason: messageOf(error), raw: bytes };
      this.publish();
    }
  }

  /** Begins to save `editor`, which {@link restore} answered or which is the first project. */
  start(editor: WasmEditor) {
    this.attach(editor);
    this.flush();
  }

  get projectId() {
    return this.editor?.projectId();
  }

  /**
   * Puts another project in the place of the open one and of the saved one. Rejects when the open one was replaced before its turn came. When `onlyIfEmpty` is
   * set, checks and writes in one transaction and returns `false` if a project is already open or saved or cannot be verified.
   */
  replace(editor: WasmEditor, onlyIfEmpty = false) {
    const { projectId } = this;
    return this.inTurn(async () => {
      if (onlyIfEmpty) return this.replaceIfEmpty(editor);
      this.expectProject(projectId);
      this.adopt(editor);
      await this.sync();
      return true;
    });
  }

  /**
   * Answers a call from outside with the JSON of the open project, if that is at the revision `expected`. Brings its latest saved state first, unless an image or
   * a map is being edited, and rejects when that cannot be brought. While the storage cannot be used at all, the project open here is the latest.
   */
  give(expected: string): Promise<Answer> {
    const given = async (): Promise<Answer> => {
      if (!this.editor) return [true, NO_PROJECT];
      const refusal = this.editor.refusalAt(expected);
      return refusal ? [true, refusal] : [false, new TextDecoder().decode(this.editor.json())];
    };
    if (this.page?.isEditing) return given();
    return this.inTurn(async () => {
      if (!(await this.sync())) throw this.unanswered();
      return given();
    });
  }

  /**
   * Puts `next` in the place of the open project for a call from outside, if that is at the revision `expected` or at any without it, and answers like
   * `get_project`. On the empty page it never takes the place of a project that another tab saved. Unless it is put there, `next` is freed. Is refused while
   * an image or a map is open, and rejects as {@link edit} does.
   */
  replaceFromOutside(next: WasmEditor, expected: string | undefined, signal: AbortSignal): Promise<Answer> {
    return this.inTurn(async () => {
      let answer: Answer | undefined;
      const replaceIfAllowed = (current: WasmEditor) => {
        signal.throwIfAborted();
        if (this.unreachable) throw new Error(this.unreachable.reason);
        const refusal = this.page ? LIST_ONLY : expected !== undefined && current.refusalAt(expected);
        if (refusal) answer = [true, refusal];
        else {
          this.adopt(next);
          answer = projectOf(next);
        }
      };
      try {
        signal.throwIfAborted();
        if (this.page) answer = [true, LIST_ONLY];
        else if (this.projectId !== undefined) await this.sync(replaceIfAllowed);
        else {
          if (this.unreachable) throw new Error(this.unreachable.reason);
          const isPut = await this.replaceIfEmpty(next, signal);
          const { editor } = this;
          if (editor) answer = isPut ? projectOf(editor) : [true, editor.refusalAt('') ?? NO_PROJECT];
        }
        if (!answer) throw this.unanswered();
        if (this.editor === next) this.events.onEdit(next);
        return answer;
      } finally {
        if (!answer || answer[0]) next.free();
      }
    });
  }

  /**
   * Takes the item for this tab and brings its latest saved state. `onWait` is called when another tab has it. Answers `missing` when the project has no such
   * item, `behind` when its latest state cannot be brought, and nothing once {@link leave} is called.
   */
  async open(item: string, onWait: () => void) {
    const page = { item, opening: new AbortController(), isEditing: false };
    this.page = page;
    if (!this.held.has(item)) {
      const release = await lockItem(item, page.opening.signal, onWait);
      if (this.page !== page) return release?.();
      if (release) this.held.set(item, release);
    }
    return this.inTurn(async () => {
      const isLatest = await this.sync();
      if (this.page !== page) return;
      if (!isLatest) return 'behind';
      if (!this.editor || !itemIds(this.editor).includes(item)) return 'missing';
      page.isEditing = true;
      return 'open';
    });
  }

  /** Ends what {@link open} began, and gives the item back once it is saved. Does so also when it throws as {@link WasmEditor.leave} does. */
  leave() {
    const { page, editor } = this;
    page?.opening.abort();
    try {
      if (page?.isEditing) editor?.leave();
    } finally {
      if (page?.isEditing && editor) {
        this.changed(editor.revision(), page.item);
        this.events.onProject(editor);
      }
      this.page = undefined;
      this.flush();
    }
  }

  changed = (revision: bigint, item: string) => {
    if (this.revision === revision) return;
    this.revision = revision;
    this.drawn.set(item, ++this.strokes);
    this.publish();
    if (!this.turn) this.schedule();
  };

  /**
   * Changes the list of images and maps in its latest saved state, and saves it. Resolves once that is done, also when only the save failed. Rejects when another
   * project took the place of the open one before that.
   */
  change(edit: Edit) {
    const { projectId } = this;
    return this.inTurn(async () => {
      await this.sync((editor) => {
        this.expectProject(projectId);
        edit(editor);
      });
    });
  }

  /**
   * Applies an edit called from outside as {@link WasmEditor.edit} does: to the item that {@link open} opened, at once, or without one to the list, as
   * {@link change} does. Rejects, having changed nothing, when the latest saved state of the list cannot be brought,
   * or when `signal` is aborted before its turn comes.
   */
  async edit(tool: string, input: string, signal?: AbortSignal): Promise<Answer> {
    const { page, editor } = this;
    let answer: Answer = [true, NO_PROJECT];
    if (!editor) return answer;
    if (!page) {
      const editIfOpen = (current: WasmEditor) => {
        signal?.throwIfAborted();
        if (current !== editor) return;
        if (this.unreachable) throw new Error(this.unreachable.reason);
        answer = this.page ? [true, OPENING] : current.edit(tool, input);
      };
      await this.inTurn(() => this.sync(editIfOpen));
      return answer;
    }
    if (!page.isEditing) return [true, OPENING];
    const before = editor.revision();
    answer = editor.edit(tool, input, page.item);
    if (editor.revision() !== before) {
      this.changed(editor.revision(), page.item);
      this.events.onEdit(editor);
    }
    return answer;
  }

  retry = () =>
    this.inTurn(async () => {
      if (this.problem?.kind === 'unavailable') {
        const raw = await this.look();
        if (raw !== undefined) {
          if (!this.editor) {
            try {
              const restored = WasmEditor.openJson(checked(raw));
              this.attach(restored);
              this.events.onProject(restored);
            } catch (error) {
              this.problem = { kind: 'recovery', reason: messageOf(error), raw };
            }
          } else {
            const reason = 'Saved data found. Download it before continuing.';
            this.problem = { kind: 'recovery', reason, raw };
          }
        }
      }
      await this.sync();
    });

  discard = () =>
    this.inTurn(async () => {
      this.problem = undefined;
      if (this.editor) this.isListChanged = true;
      else this.isDiscarding = true;
      await this.sync();
    });

  dispose() {
    this.listeners.abort();
    window.removeEventListener('beforeunload', this.warn);
    this.clear();
    this.channel?.close();
    this.page?.opening.abort();
    this.page = undefined;
    this.editor = undefined;
    this.isDiscarding = false;
    this.drawn.clear();
    this.releaseHeld();
  }

  private expectProject(id: string | undefined) {
    if (this.projectId !== id) throw new Error('another project was saved in the place of this one');
  }

  private unanswered() {
    return new Error(this.problem?.reason ?? 'The page was closed');
  }

  private attach(editor: WasmEditor) {
    this.editor = editor;
    this.revision = editor.revision();
  }

  private adopt(editor: WasmEditor) {
    this.attach(editor);
    this.drawn.clear();
    this.isDiscarding = false;
    this.isReplaced = true;
    this.events.onProject(editor);
  }

  private async look() {
    try {
      const { serial, bytes } = await transact('readonly', (store) => read(store));
      this.seen = serial;
      this.isListChanged = false;
      this.problem = undefined;
      return bytes;
    } catch (error) {
      this.problem = { kind: 'unavailable', reason: messageOf(error) };
    }
    this.publish();
  }

  private flush = () => void this.inTurn(() => this.sync());

  private async inTurn<T>(work: () => Promise<T>) {
    while (this.turn) await this.turn;
    const { strokes } = this;
    const answer = work();
    const end = () => {
      this.turn = undefined;
      this.releaseHeld();
      if (this.strokes !== strokes) this.schedule();
    };
    this.turn = answer.then(end, end);
    return answer;
  }

  private releaseHeld() {
    for (const [item, release] of this.held) {
      if (item === this.page?.item || this.drawn.has(item)) continue;
      this.held.delete(item);
      release();
    }
  }

  private async replaceIfEmpty(editor: WasmEditor, signal?: AbortSignal) {
    if (this.listeners.signal.aborted || this.editor) return false;
    this.clear();
    if (this.unreachable) {
      this.adopt(editor);
      this.publish();
      return true;
    }
    let opened: WasmEditor | undefined;
    try {
      const result = await transact('readwrite', async (store) => {
        const { serial, bytes } = await read(store);
        if (bytes !== undefined) {
          opened = WasmEditor.openJson(checked(bytes));
          return { kind: 'existing' as const, serial };
        }
        signal?.throwIfAborted();
        const next = Math.max(serial ?? 0, this.seen ?? 0) + 1;
        store.put(editor.json(), 'latest');
        store.put(next, 'serial');
        return { kind: 'saved' as const, serial: next };
      });
      if (result.kind === 'existing' && opened) {
        this.seen = result.serial;
        this.isListChanged = this.isDiscarding = false;
        this.attach(opened);
        this.problem = undefined;
        this.events.onProject(opened);
        return false;
      }
      this.adopt(editor);
      this.seen = result.serial;
      this.isListChanged = this.isReplaced = false;
      this.problem = undefined;
      this.channel?.postMessage(result.serial);
      return true;
    } catch (error) {
      opened?.free();
      if (signal?.aborted) throw error;
      this.problem = { kind: 'failed', reason: messageOf(error) };
      return false;
    } finally {
      this.publish();
    }
  }

  private async sync(edit?: Edit) {
    if (this.listeners.signal.aborted) return false;
    this.clear();
    if (this.unreachable) {
      if (edit) this.apply(edit);
      this.publish();
      return true;
    }
    const step: Step = { isLatest: false, strokes: 0 };
    try {
      const serial = await transact('readwrite', (store) => this.write(store, step, edit));
      if (serial !== undefined) {
        if (!step.merged) this.seen = serial;
        for (const [item, stroke] of this.drawn) if (stroke <= step.strokes) this.drawn.delete(item);
        this.isListChanged = this.isReplaced = this.isDiscarding = false;
        this.channel?.postMessage(serial);
      }
      this.problem = undefined;
    } catch (error) {
      if (edit && !step.isLatest) throw error;
      this.problem = { kind: 'failed', reason: messageOf(error) };
    } finally {
      step.merged?.free();
      this.publish();
    }
    if (step.refusal) throw step.refusal;
    return step.isLatest;
  }

  private async write(store: IDBObjectStore, step: Step, edit?: Edit) {
    const { serial, bytes } = await read(store, this.seen);
    if (bytes !== undefined && serial !== this.seen && !this.isReplaced) {
      await pause(store);
      if (!this.editor) {
        const opened = WasmEditor.openJson(checked(bytes));
        this.seen = serial;
        this.isListChanged = false;
        this.isDiscarding = false;
        this.attach(opened);
        this.events.onProject(opened);
      } else {
        const editor = this.editor;
        const item = this.page?.isEditing ? this.page.item : undefined;
        if (item && editor.images().includes(item)) {
          if (!this.isDirty()) return;
          step.strokes = this.strokes;
          step.merged = editor.openWith(checked(bytes), [...this.drawn.keys()]);
        } else {
          const own = new Set(this.drawn.keys());
          if (item) own.add(item);
          editor.takeSaved(checked(bytes), [...own]);
          this.seen = serial;
          this.isListChanged = false;
          this.attach(editor);
          this.events.onProject(editor);
        }
      }
      await pause(store);
    }
    step.isLatest = true;
    try {
      if (edit) this.apply(edit);
    } catch (refusal) {
      step.refusal = refusal;
    }
    if (!this.editor) {
      if (!this.isDiscarding) return;
      const next = Math.max(serial ?? 0, this.seen ?? 0) + 1;
      store.delete('latest');
      store.put(next, 'serial');
      return next;
    }
    if (!this.isDirty()) return;
    if (!step.merged) step.strokes = this.strokes;
    const json = (step.merged ?? this.current()).json();
    await pause(store);
    const next = Math.max(serial ?? 0, this.seen ?? 0) + 1;
    store.put(json, 'latest');
    store.put(next, 'serial');
    return next;
  }

  private apply(edit: Edit) {
    const editor = this.current();
    const before = new Set(itemIds(editor));
    edit(editor);
    if (this.editor !== editor || editor.revision() === this.revision) return;
    const left = new Set(itemIds(editor));
    for (const added of left.difference(before)) this.drawn.set(added, ++this.strokes);
    for (const deleted of before.difference(left)) this.drawn.delete(deleted);
    this.isListChanged = true;
    this.revision = editor.revision();
    this.events.onProject(editor);
  }

  private current() {
    if (!this.editor) throw new Error('The page was closed');
    return this.editor;
  }

  private get unreachable() {
    return this.problem?.kind === 'failed' ? undefined : this.problem;
  }

  private isDirty() {
    return this.drawn.size > 0 || this.isListChanged || this.isReplaced;
  }

  private publish() {
    if (this.listeners.signal.aborted) return;
    const isDirty = this.isDirty();
    if (isDirty) window.addEventListener('beforeunload', this.warn);
    else window.removeEventListener('beforeunload', this.warn);
    this.events.onState({ isDirty, problem: this.problem });
  }

  private warn = (event: BeforeUnloadEvent) => {
    event.preventDefault();
    event.returnValue = true;
  };

  private schedule() {
    if (!this.problem) {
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
}

function projectOf(editor: WasmEditor): Answer {
  const [isError, text] = editor.read('get_project', '{}');
  return [isError, text];
}

function newChannel() {
  if (typeof BroadcastChannel === 'undefined') return;
  return new BroadcastChannel(deploymentKey());
}

function checked(bytes: unknown) {
  if (!ArrayBuffer.isView(bytes) || Object.prototype.toString.call(bytes) !== '[object Uint8Array]')
    throw new Error('Invalid saved project');
  return new Uint8Array(bytes.buffer, bytes.byteOffset, bytes.byteLength);
}

async function read(store: IDBObjectStore, seen?: number) {
  const stored: unknown = await answerOf(store.get('serial'));
  const serial = typeof stored === 'number' && Number.isSafeInteger(stored) ? stored : undefined;
  if (serial !== undefined && serial === seen) return { serial };
  const bytes: unknown = await answerOf(store.get('latest'));
  return { serial: serial ?? (bytes === undefined ? undefined : 0), bytes };
}

/** Lets input and drawing in between two steps, without letting another transaction in. */
async function pause(store: IDBObjectStore) {
  await answerOf(store.get('serial'));
}

function answerOf<T>(request: IDBRequest<T>) {
  return new Promise<T>((resolve, reject) => {
    request.addEventListener('success', () => resolve(request.result));
    request.addEventListener('error', () => reject(request.error));
  });
}

/** Runs `work` in one transaction, which it keeps open by awaiting nothing but requests to the store. Nothing is written when it fails. */
function transact<T>(mode: IDBTransactionMode, work: (store: IDBObjectStore) => Promise<T>) {
  return new Promise<T>((resolve, reject) => {
    const request = indexedDB.open(deploymentKey());
    request.addEventListener('upgradeneeded', () => request.result.createObjectStore('projects'));
    request.addEventListener('error', () => reject(request.error));
    request.addEventListener('success', () => {
      const db = request.result;
      try {
        const tx = db.transaction('projects', mode);
        tx.addEventListener('abort', () => reject(tx.error ?? new Error('Transaction aborted')));
        work(tx.objectStore('projects')).then(
          (answer) => tx.addEventListener('complete', () => resolve(answer)),
          (error) => {
            reject(error);
            if (!tx.error) tx.abort();
          },
        );
      } catch (error) {
        reject(error);
      } finally {
        db.close();
      }
    });
  });
}
