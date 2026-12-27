import { type RefObject, useLayoutEffect } from 'react';

import { paint } from './editor/core';
import type { Size } from './editor/viewport';
import { messageOf } from './messageOf';

/**
 * Draws each canvas of the list that has a `data-picture` while it is in view, and frees its pixels once it is not.
 * `pictureOf` gets that attribute. A new `pictureOf` draws the canvases in view again.
 */
export function useVisiblePictures(
  list: RefObject<HTMLElement | null>,
  pictureOf: (key: string) => Size & { pixels: Uint8Array },
  onError: (message: string) => void,
) {
  useLayoutEffect(() => {
    if (!list.current) return;
    const observer = new IntersectionObserver((entries) => {
      for (const { target, isIntersecting } of entries) {
        if (!(target instanceof HTMLCanvasElement) || !target.isConnected) continue;
        if (!isIntersecting) {
          target.width = 0;
          continue;
        }
        try {
          const { width, height, pixels } = pictureOf(target.dataset.picture ?? '');
          target.width = width;
          target.height = height;
          paint(target, pixels, 0, 0, width);
        } catch (error) {
          onError(messageOf(error));
        }
      }
    });
    for (const canvas of list.current.querySelectorAll('[data-picture]')) observer.observe(canvas);
    return () => observer.disconnect();
  }, [list, pictureOf, onError]);
}
