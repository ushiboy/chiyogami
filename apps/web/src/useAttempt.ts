import { useLayoutEffect, useRef } from 'react';

import { messageOf } from './messageOf';

type Report = (message: string) => void;

/** Runs one action at a time and tells why it failed: where `attempt` says, or to `onGone` once the component is no longer shown. */
export function useAttempt(onGone: Report) {
  const isBusy = useRef(false);
  const isShown = useRef(false);
  useLayoutEffect(() => {
    isShown.current = true;
    return () => {
      isShown.current = false;
    };
  }, []);
  async function attempt(action: () => unknown, onError: Report) {
    if (isBusy.current) return;
    isBusy.current = true;
    onError('');
    try {
      await action();
    } catch (error) {
      (isShown.current ? onError : onGone)(messageOf(error));
    } finally {
      isBusy.current = false;
    }
  }
  return { attempt, isBusy };
}
