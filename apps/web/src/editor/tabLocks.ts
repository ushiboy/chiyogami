import { deploymentKey } from '../deploymentKey';

const PROJECT = deploymentKey();
export const EDITING = 'editing';
export const REPLACING = 'replacing';
const SHARED_PROJECT: Lock = { slot: EDITING, name: PROJECT, mode: 'shared' };

/**
 * Keeps other tabs from editing the same image, and from deleting or replacing what is edited in this one. The browser lets go of the locks of a tab that
 * closes. Without the Web Locks API, which browsers offer on https and localhost only, every lock is granted.
 */
export class TabLocks {
  private readonly held = new Map<string, () => Promise<unknown>>();
  private readonly trying = new Map<string, Promise<boolean>>();
  private released: Promise<void> = Promise.resolve();

  /** Waits until no other tab edits the image or replaces the project. Answers false once `signal` is aborted. */
  async waitForImage(id: string, signal: AbortSignal, onWait: () => void) {
    for (const lock of [SHARED_PROJECT, imageLock(id)]) {
      if (lock === SHARED_PROJECT && this.held.has(REPLACING)) {
        void this.request(lock, { signal });
        continue;
      }
      if (await this.try(lock)) continue;
      if (signal.aborted) return false;
      onWait();
      if (!(await this.request(lock, { signal }))) return false;
    }
    return !signal.aborted;
  }

  tryImage(id: string) {
    return this.try(imageLock(id));
  }

  /** Keeps other tabs from replacing the project. */
  async tryEditing() {
    return this.held.has(REPLACING) || this.try(SHARED_PROJECT);
  }

  /** Reserves the project for its replacement, which no tab may be editing. */
  async tryProject() {
    const wasEditing = this.held.has(EDITING);
    this.release(EDITING);
    const isReserved = await this.try({ slot: REPLACING, name: PROJECT });
    if (!isReserved && wasEditing) void this.request(SHARED_PROJECT, {});
    return isReserved;
  }

  isImageElsewhere(id: string) {
    return this.isElsewhere(imageLock(id).name, [id]);
  }

  isProjectElsewhere() {
    return this.isElsewhere(PROJECT, [EDITING, REPLACING]);
  }

  /** Gives back every other lock. `kept` holds IDs of images, {@link EDITING} for the shared lock of the project and {@link REPLACING} for the exclusive one. */
  keepOnly(kept: ReadonlySet<string>) {
    for (const slot of this.held.keys()) if (!kept.has(slot)) this.release(slot);
  }

  /** The browser takes a lock back only some time after it is let go, and until then refuses it to this tab as well. */
  private release(slot: string) {
    const giveBack = this.held.get(slot);
    if (!giveBack) return;
    this.held.delete(slot);
    this.released = Promise.all([this.released, giveBack()]).then(() => {});
  }

  private try(lock: Lock) {
    let trial = this.trying.get(lock.slot);
    if (!trial) {
      trial = this.request(lock, { ifAvailable: true }).finally(() => this.trying.delete(lock.slot));
      this.trying.set(lock.slot, trial);
    }
    return trial;
  }

  private async request({ slot, name, mode = 'exclusive' }: Lock, options: LockOptions) {
    await this.released;
    if (this.held.has(slot) || !('locks' in navigator)) return true;
    return new Promise<boolean>((resolve) => {
      const returned: Promise<unknown> = navigator.locks
        .request(name, { ...options, mode }, (lock) => {
          resolve(lock !== null);
          if (!lock || this.held.has(slot)) return;
          return new Promise<void>((letGo) => {
            this.held.set(slot, () => {
              letGo();
              return returned;
            });
          });
        })
        .catch(() => resolve(!options.signal?.aborted));
    });
  }

  private async isElsewhere(name: string, ownSlots: string[]) {
    if (!('locks' in navigator)) return false;
    await this.released;
    try {
      const { held = [] } = await navigator.locks.query();
      return held.filter((lock) => lock.name === name).length > ownSlots.filter((slot) => this.held.has(slot)).length;
    } catch {
      return false;
    }
  }
}

interface Lock {
  slot: string;
  name: string;
  mode?: LockMode;
}

function imageLock(id: string): Lock {
  return { slot: id, name: `${PROJECT} ${id}` };
}
