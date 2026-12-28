import { type MouseEvent, useLayoutEffect, useRef } from 'react';

/** Call the returned function when a deletion takes away the button its dialog was opened from. If it came from the keyboard, the next render focuses `find()`. */
export function useFocusAfterDeletion(find: () => HTMLElement | null | undefined) {
  const losesFocus = useRef(false);
  useLayoutEffect(() => {
    if (!losesFocus.current) return;
    losesFocus.current = false;
    find()?.focus({ preventScroll: true });
  });
  return (event: MouseEvent) => {
    losesFocus.current = event.detail === 0;
  };
}
