import { deploymentKey } from '../deploymentKey';
import { messageOf } from '../messageOf';
import { WasmEditor } from './core';
import { EDITING, REPLACING, TabLocks } from './tabLocks';

const IDLE_MS = 500;
const MAX_WAIT_MS = 5000;
const LOST_CHANGE = 'Another tab saved this project first, so your last change was not saved. Make it again.';
const IMAGE_IS_OPEN = 'This image is open in another tab. Leave it there first.';
const PROJECT_IS_OPEN = 'An image of this project is open in another tab. Leave it there first.';
const NOTHING: Unsaved = { project: false, list: false, images: new Set(), added: new Set() };

export type SaveProblem =
  | { kind: 'failed'; reason: string }
  | { kind: 'unavailable'; reason: string; dirty: boolean }
  | { kind: 'recovery'; reason: string; raw: unknown; dirty: boolean };
export type SaveState = { kind: 'clean' | 'dirty' | 'saving' } | SaveProblem;

interface Unsaved {
  project: boolean;
  list: boolean;
  images: ReadonlySet<string>;
  added: ReadonlySet<string>;
}

interface Saved {
  serial: number | undefined;
  bytes?: unknown;
}

type Outcome<T> = { answer: T } | { refusal: unknown };

interface Step<T> {
  hasRead: boolean;
  isLost: boolean;
  taken: Unsaved;
  merged?: WasmEditor;
  outcome?: Outcome<T>;
}

interface Events {
  onState: (state: SaveState) => void;
  /** The open project is `editor` from now on, or its images changed. */
  onProject: (editor: WasmEditor) => void;
  onNotice: (message: string) => void;
}

/**
 * Keeps the open project and the one saved in this browser together, while other tabs do the same with theirs. The saved project has a serial number that
 * every save raises, so a different number means that another tab saved. What is unsaved here is then put into the project as it was saved last, in one
 * transaction, and the open project takes in the rest only while no image is being edited.
 */
export class Autosave {
  private readonly events: Events;
  private readonly locks = new TabLocks();
  private readonly listeners = new AbortController();
  private readonly channel = newChannel();
  private editor?: WasmEditor;
  private revision = 0n;
  private unsaved = NOTHING;
  private seen?: number;
  private state: SaveState = { kind: 'clean' };
  private turn?: Promise<void>;
  private page?: { image: string; opening: AbortController; isEditing: boolean };
  private readonly deleting = new Set<string>();
  private isEditedInTurn = false;
  private idle?: number;
  private deadline?: number;

  constructor(events: Events) {
    this.events = events;
    const { signal } = this.listeners;
    window.addEventListener('pagehide', this.flush, { signal });
    document.addEventListener(
      'visibilitychange',
      () => {
        if (document.visibilityState === 'hidden') this.flush();
      },
      { signal },
    );
    this.channel?.addEventListener('message', this.refresh);
  }

  async restore() {
    let saved: Saved;
    try {
      saved = await transact('readonly', (store) => read(store));
    } catch (error) {
      this.publish({ kind: 'unavailable', reason: messageOf(error), dirty: false });
      return;
    }
    if (this.listeners.signal.aborted) return;
    if (saved.bytes === undefined) return;
    this.seen = saved.serial;
    try {
      return WasmEditor.openJson(checked(saved.bytes));
    } catch (error) {
      this.publish({ kind: 'recovery', reason: messageOf(error), raw: saved.bytes, dirty: false });
    }
  }

  attach(editor: WasmEditor) {
    this.editor = editor;
    this.revision = editor.revision();
  }

  /** Puts another project in the place of the open one and of the saved one. Refuses while another tab edits an image. */
  replace(editor: WasmEditor) {
    return this.inTurn(async () => {
      if (!(await this.locks.tryProject())) throw new Error(PROJECT_IS_OPEN);
      this.clear();
      this.attach(editor);
      this.unsaved = { ...NOTHING, project: true };
      this.events.onProject(editor);
      this.publishUnsaved();
    });
  }

  async checkReplaceable() {
    if (await this.locks.isProjectElsewhere()) throw new Error(PROJECT_IS_OPEN);
  }

  /**
   * Takes the image for this tab and brings its latest saved state. `onWait` is called when another tab has it. Answers `missing` when the project has no such
   * image, `behind` when its latest state cannot be brought before what is unsaved is saved, `unread` when a project read before cannot be read now, and nothing
   * once {@link leave} is called.
   */
  async open(image: string, onWait: () => void) {
    const page = { image, opening: new AbortController(), isEditing: false };
    this.page = page;
    if (!(await this.locks.waitForImage(image, page.opening.signal, onWait))) {
      this.settle();
      return;
    }
    return this.inTurn(async () => {
      if (this.page !== page) return;
      const isBehind = this.isWritable() && (await this.isBehind());
      const { project, images, added } = this.unsaved;
      const isOwn = project || images.has(image) || added.has(image);
      const { seen } = this;
      if (this.state.kind === 'unavailable' && seen !== undefined && !isOwn) return 'unread';
      if (isAny(this.unsaved)) {
        if (isBehind && !isOwn) return 'behind';
      } else if (this.isWritable() && (isBehind || seen === undefined)) {
        await this.sync(undefined, true);
        if (isBehind && this.seen === seen) return 'unread';
      }
      if (this.page !== page) return;
      if (!this.editor?.images().includes(image)) return 'missing';
      page.isEditing = true;
      return 'open';
    });
  }

  /** Ends what {@link open} began, and gives the image back once it is saved. */
  leave() {
    const { page, editor } = this;
    page?.opening.abort();
    if (page?.isEditing && editor) {
      editor.leaveImage();
      this.changed(editor.revision(), page.image);
      this.events.onProject(editor);
    }
    this.page = undefined;
    if (this.state.kind === 'dirty') this.flush();
    else this.refresh();
    this.settle();
  }

  changed = (revision: bigint, image: string) => {
    if (this.revision === revision) return;
    this.revision = revision;
    this.unsaved = { ...this.unsaved, images: new Set([...this.unsaved.images, image]) };
    this.isEditedInTurn = true;
    if (this.state.kind === 'failed') this.warnWhileUnsaved();
    else this.publishUnsaved();
    if (this.isWritable() && !this.turn) this.schedule();
  };

  /**
   * Changes the list of images in its latest saved state, and saves it. Resolves once that is done, also when only the save failed. Refuses while another tab
   * replaces the project, once it was replaced, and while another tab edits the image `deleted`.
   */
  change<T>(edit: (editor: WasmEditor) => T, deleted?: string): Promise<T> {
    return this.inTurn(async () => {
      if (!(await this.locks.tryEditing())) throw new Error(PROJECT_IS_OPEN);
      if (deleted) {
        if (!(await this.locks.tryImage(deleted))) throw new Error(IMAGE_IS_OPEN);
        this.deleting.add(deleted);
      }
      if (this.isWritable()) return this.sync(edit);
      const outcome = this.apply(edit);
      if ('refusal' in outcome) throw outcome.refusal;
      this.publishUnsaved();
      return outcome.answer;
    });
  }

  async checkDeletable(image: string) {
    if (await this.locks.isImageElsewhere(image)) throw new Error(IMAGE_IS_OPEN);
  }

  deleteImage(image: string) {
    return this.change((editor) => editor.deleteImage(image), image);
  }

  retry = () =>
    this.inTurn(async () => {
      if (this.state.kind === 'unavailable') {
        try {
          const { serial, bytes } = await transact('readonly', (store) => read(store));
          if (bytes !== undefined && this.seen === undefined) {
            this.seen = serial;
            const reason = 'Saved data found. Download it before continuing.';
            this.publish({ kind: 'recovery', reason, raw: bytes, dirty: isAny(this.unsaved) });
            return;
          }
          this.publish({ kind: 'clean' });
        } catch (error) {
          this.publish({ ...this.state, reason: messageOf(error) });
          return;
        }
      }
      if (this.isWritable()) await this.sync();
    });

  discard = () =>
    this.inTurn(async () => {
      if (this.state.kind !== 'recovery') return;
      try {
        await this.checkReplaceable();
        const isDeleted = await transact('readwrite', async (store) => {
          const { serial } = await read(store, this.seen);
          if (serial !== this.seen) return false;
          store.delete('latest');
          store.put(following(serial), 'serial');
          return true;
        });
        this.publish({ kind: isAny(this.unsaved) ? 'dirty' : 'clean' });
        if (isDeleted) this.seen = undefined;
        else await this.sync();
      } catch (error) {
        this.publish({ ...this.state, reason: messageOf(error) });
      }
    });

  dispose() {
    this.listeners.abort();
    window.removeEventListener('beforeunload', this.warn);
    this.clear();
    this.channel?.close();
    this.page?.opening.abort();
    this.page = undefined;
    this.editor = undefined;
    this.locks.keepOnly(new Set());
  }

  private flush = () => {
    if (this.editor && !this.turn && (this.state.kind === 'dirty' || this.state.kind === 'failed'))
      void this.inTurn(() => this.sync());
  };

  private refresh = () => {
    void this.inTurn(async () => {
      if (this.page?.isEditing || isAny(this.unsaved) || !this.isWritable()) return;
      if (await this.isBehind()) await this.sync();
    });
  };

  private async inTurn<T>(work: () => Promise<T>) {
    while (this.turn) await this.turn;
    this.isEditedInTurn = false;
    const answer = work();
    this.turn = answer.then(
      () => this.endTurn(),
      () => this.endTurn(),
    );
    return answer;
  }

  private endTurn() {
    this.turn = undefined;
    this.settle();
    if (this.state.kind === 'dirty') this.flush();
    else if (this.state.kind === 'failed' && this.isEditedInTurn) this.schedule();
  }

  private settle() {
    if (this.turn) return;
    const { project, list, images } = this.unsaved;
    if (!list) this.deleting.clear();
    const kept = new Set([...images, ...this.deleting]);
    if (this.page) kept.add(this.page.image);
    if (this.page || images.size > 0) kept.add(EDITING);
    if (project) kept.add(REPLACING);
    this.locks.keepOnly(kept);
  }

  private async isBehind() {
    try {
      const serial = await transact('readonly', readSerial);
      return (serial ?? 0) !== (this.seen ?? 0);
    } catch (error) {
      this.publish({ kind: 'unavailable', reason: messageOf(error), dirty: isAny(this.unsaved) });
      return false;
    }
  }

  private async sync(): Promise<void>;
  private async sync<T>(edit: ((editor: WasmEditor) => T) | undefined, isFirst?: boolean): Promise<T>;
  private async sync<T>(edit?: (editor: WasmEditor) => T, isFirst = false) {
    this.clear();
    if (isAny(this.unsaved)) this.publish({ kind: 'saving' });
    const step: Step<T> = { hasRead: false, isLost: false, taken: NOTHING };
    try {
      const saved = await transact('readwrite', (store) => this.write(store, step, edit, isFirst));
      if (saved !== undefined) {
        if (!step.merged) this.seen = saved;
        this.channel?.postMessage(saved);
      }
      if (step.isLost) this.publish({ kind: 'failed', reason: LOST_CHANGE });
      else this.publish({ kind: isAny(this.unsaved) ? 'dirty' : 'clean' });
    } catch (error) {
      if (edit) step.outcome ??= step.hasRead ? { refusal: error } : this.apply(edit);
      this.fail(error, step.taken);
    } finally {
      step.merged?.free();
    }
    if (!step.outcome) return;
    if ('answer' in step.outcome) return step.outcome.answer;
    if (edit) throw step.outcome.refusal;
    this.events.onNotice(messageOf(step.outcome.refusal));
  }

  private async write<T>(store: IDBObjectStore, step: Step<T>, edit?: (editor: WasmEditor) => T, isFirst = false) {
    const saved = await read(store, this.seen);
    const { serial, bytes } = saved;
    step.hasRead = true;
    if (bytes !== undefined && serial !== this.seen && !this.unsaved.project) {
      await pause(store);
      const { list, images, added } = this.unsaved;
      if (this.page?.isEditing) {
        step.isLost = list;
        if (!hasImages(this.unsaved)) return;
        step.merged = this.openSaved(saved);
        this.take(step, { ...NOTHING, images, added });
      } else {
        const opened = this.openSaved(saved);
        if (list || (edit && !opened.isSameProject(this.current()))) step.outcome = { refusal: new Error(LOST_CHANGE) };
        this.unsaved = { ...this.unsaved, list: false };
        this.seen = serial;
        this.attach(opened);
        this.events.onProject(opened);
      }
      await pause(store);
    }
    if (edit) step.outcome ??= this.apply(edit);
    if (!step.merged) {
      const isNew = isFirst && bytes === undefined && this.seen === undefined;
      if (!isAny(this.unsaved) && !isNew) return;
      this.take(step, this.unsaved);
    }
    const json = (step.merged ?? this.current()).json();
    await pause(store);
    const next = following(serial, this.seen);
    store.put(json, 'latest');
    store.put(next, 'serial');
    return next;
  }

  private openSaved({ serial, bytes }: Saved) {
    const { images, added } = this.unsaved;
    try {
      return this.current().openWithImages(checked(bytes), [...images.difference(added)], [...added]);
    } catch (error) {
      if (hasImages(this.unsaved)) throw error;
      this.seen = serial;
      throw new UnreadableError(bytes, error);
    }
  }

  private take(step: Pick<Step<unknown>, 'taken'>, taken: Unsaved) {
    step.taken = taken;
    this.unsaved = { ...NOTHING, list: this.unsaved.list && !taken.list };
    this.publish({ kind: 'saving' });
  }

  private fail(error: unknown, taken: Unsaved) {
    if (!this.editor) return;
    this.unsaved = {
      project: taken.project || this.unsaved.project,
      list: taken.list || this.unsaved.list,
      images: taken.images.union(this.unsaved.images),
      added: taken.added.union(this.unsaved.added),
    };
    if (error instanceof UnreadableError)
      this.publish({ kind: 'recovery', reason: error.message, raw: error.raw, dirty: isAny(this.unsaved) });
    else this.publish({ kind: 'failed', reason: messageOf(error) });
  }

  private current() {
    if (!this.editor) throw new Error('The page was closed');
    return this.editor;
  }

  private apply<T>(edit: (editor: WasmEditor) => T): Outcome<T> {
    try {
      const editor = this.current();
      const { project, list, images, added } = this.unsaved;
      const saved = new Map(editor.images().map((image) => [image, editor.imageName(image)]));
      for (const image of added) saved.delete(image);
      const answer = edit(editor);
      if (editor.revision() !== this.revision) {
        const left = new Set(editor.images());
        this.unsaved = {
          project,
          list: list || [...saved].some(([image, name]) => !left.has(image) || editor.imageName(image) !== name),
          images: images.intersection(left),
          added: left.difference(saved),
        };
        this.revision = editor.revision();
        this.events.onProject(editor);
      }
      return { answer };
    } catch (error) {
      return { refusal: error };
    }
  }

  private isWritable() {
    return !('dirty' in this.state);
  }

  private publishUnsaved() {
    const dirty = isAny(this.unsaved);
    this.publish('dirty' in this.state ? { ...this.state, dirty } : { kind: dirty ? 'dirty' : 'clean' });
  }

  private publish(state: SaveState) {
    if (this.listeners.signal.aborted) return;
    this.state = state;
    this.warnWhileUnsaved();
    this.events.onState(state);
  }

  private warnWhileUnsaved() {
    if (this.state.kind === 'saving' || isAny(this.unsaved)) window.addEventListener('beforeunload', this.warn);
    else window.removeEventListener('beforeunload', this.warn);
  }

  private warn = (event: BeforeUnloadEvent) => {
    event.preventDefault();
    event.returnValue = true;
  };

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
}

class UnreadableError extends Error {
  readonly raw: unknown;
  constructor(raw: unknown, reason: unknown) {
    super(messageOf(reason));
    this.raw = raw;
  }
}

function newChannel() {
  if (typeof BroadcastChannel === 'undefined') return;
  return new BroadcastChannel(deploymentKey('chiyogami'));
}

function isAny(unsaved: Unsaved) {
  return unsaved.project || unsaved.list || hasImages(unsaved);
}

function hasImages({ images, added }: Unsaved) {
  return images.size > 0 || added.size > 0;
}

function following(serial = 0, seen = 0) {
  return Math.max(serial, seen) + 1;
}

function checked(bytes: unknown) {
  if (!ArrayBuffer.isView(bytes) || Object.prototype.toString.call(bytes) !== '[object Uint8Array]')
    throw new Error('Invalid saved project');
  return new Uint8Array(bytes.buffer, bytes.byteOffset, bytes.byteLength);
}

async function read(store: IDBObjectStore, seen?: number): Promise<Saved> {
  const serial = await readSerial(store);
  if (serial !== undefined && serial === seen) return { serial };
  const bytes: unknown = await answerOf(store.get('latest'));
  return { serial: serial ?? (bytes === undefined ? undefined : 0), bytes };
}

async function readSerial(store: IDBObjectStore) {
  const serial: unknown = await answerOf(store.get('serial'));
  return typeof serial === 'number' && Number.isSafeInteger(serial) ? serial : undefined;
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
    const request = indexedDB.open(deploymentKey('chiyogami'));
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
