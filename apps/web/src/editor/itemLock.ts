import { deploymentKey } from '../deploymentKey';

/**
 * Keeps other tabs from editing the image or the map until the answered function is called or the tab closes. Without the Web Locks API, which browsers offer
 * on https and localhost only, the lock is granted. `onWait` is called when another tab has it. Answers nothing once `signal` is aborted.
 */
export async function lockItem(item: string, signal: AbortSignal, onWait: () => void) {
  const ask = (options: LockOptions) =>
    new Promise<(() => void) | undefined>((resolve) => {
      navigator.locks
        .request(`${deploymentKey()} ${item}`, options, (lock) => lock && new Promise<void>((letGo) => resolve(letGo)))
        .then(() => resolve(undefined))
        .catch(() => resolve(signal.aborted ? undefined : () => {}));
    });
  if (!('locks' in navigator)) return () => {};
  const release = await ask({ ifAvailable: true });
  if (release || signal.aborted) return release;
  onWait();
  return ask({ signal });
}
